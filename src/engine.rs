use eframe::egui;
use serde_json::{json, Value};
#[cfg(windows)]
use std::os::windows::process::CommandExt;
use std::{
    env, fs,
    io::{BufRead, BufReader, Write},
    path::{Path, PathBuf},
    process::{Child, Command, Stdio},
    sync::mpsc::{channel, Receiver, Sender},
    thread,
};

pub fn engine_dir() -> PathBuf {
    #[cfg(test)]
    if let Some(dir) = env::var_os("NEXORA_ENGINE") {
        return dir.into();
    }
    env::current_exe().unwrap().parent().unwrap().join("engine")
}

// Each profile owns a private stdio pair. No shared daemon or localhost RPC listener.
struct Outgoing {
    message: Value,
    directory: Option<(PathBuf, bool)>,
}
pub struct Engine {
    child: Child,
    out: Sender<Outgoing>,
    input: Receiver<Value>,
}

impl Engine {
    pub fn spawn(dir: &Path, home: &Path, cwd: &Path, ctx: egui::Context) -> Result<Self, String> {
        fs::create_dir_all(home)
            .and_then(|_| fs::create_dir_all(cwd))
            .map_err(|e| e.to_string())?;
        let executable = if cfg!(windows) {
            "bin/codex.exe"
        } else {
            "bin/codex"
        };
        let mut cmd = Command::new(dir.join(executable));
        // The offline test server listens only on this machine.
        #[cfg(test)]
        cmd.env("NO_PROXY", "127.0.0.1,localhost");
        for (k, _) in env::vars_os() {
            let key = k.to_string_lossy().to_ascii_uppercase();
            if key.starts_with("CODEX_")
                || key.starts_with("OPENAI_")
                || key.starts_with("CHATGPT_")
            {
                cmd.env_remove(k);
            }
        }
        let mut paths = vec![dir.join("codex-path"), dir.join("bin")];
        paths.extend(env::split_paths(&env::var_os("PATH").unwrap_or_default()));
        cmd.env("CODEX_HOME", home)
            .env("PATH", env::join_paths(paths).map_err(|e| e.to_string())?)
            .current_dir(cwd)
            .args([
                "app-server",
                "--stdio",
                "-c",
                "cli_auth_credentials_store=\"keyring\"",
            ]);
        #[cfg(windows)]
        cmd.creation_flags(0x08000000)
            .args(["-c", "windows.sandbox=\"unelevated\""]);
        let mut child = cmd
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::null())
            .spawn()
            .map_err(|e| {
                format!(
                    "Не удалось запустить engine/{executable}. Проверьте установку приложения. {e}"
                )
            })?;
        let mut stdin = child.stdin.take().unwrap();
        let stdout = child.stdout.take().unwrap();
        let (out, rx) = channel::<Outgoing>();
        let (tx, input) = channel();
        let errors = tx.clone();
        let wake = ctx.clone();
        thread::spawn(move || {
            for Outgoing {
                message: msg,
                directory,
            } in rx
            {
                // A disconnected network drive must never block the UI thread.
                if let Some((path, create)) = directory {
                    if (create && fs::create_dir_all(&path).is_err()) || !path.is_dir() {
                        let _=errors.send(serde_json::json!({"id":msg["id"],"error":{"message":if create {"Папка беседы недоступна."}else{"Папка проекта недоступна. Выберите другую папку."}}}));
                        wake.request_repaint();
                        continue;
                    }
                }
                if writeln!(stdin, "{msg}")
                    .and_then(|_| stdin.flush())
                    .is_err()
                {
                    break;
                }
            }
        });
        thread::spawn(move || {
            for line in BufReader::new(stdout).lines().map_while(Result::ok) {
                if let Ok(msg) = serde_json::from_str::<Value>(&line) {
                    if tx.send(msg).is_err() {
                        return;
                    }
                    ctx.request_repaint();
                }
            }
            let _ = tx.send(json!({"method":"nexora/disconnected"}));
            ctx.request_repaint();
        });
        Ok(Self { child, out, input })
    }
    pub fn send(&self, msg: Value) {
        self.send_checked(msg, None);
    }
    pub fn send_checked(&self, message: Value, directory: Option<(PathBuf, bool)>) {
        let _ = self.out.send(Outgoing { message, directory });
    }
    pub fn read(&self) -> Option<Value> {
        self.input.try_recv().ok()
    }
    #[cfg(test)]
    pub fn wait(&self) -> Value {
        self.input
            .recv_timeout(std::time::Duration::from_secs(30))
            .unwrap()
    }
}
impl Drop for Engine {
    fn drop(&mut self) {
        let _ = self.child.kill();
        let _ = self.child.wait();
    }
}

pub fn auth_allowed(s: &str) -> bool {
    url::Url::parse(s).is_ok_and(|u| {
        u.scheme() == "https"
            && u.host_str() == Some("auth.openai.com")
            && u.username().is_empty()
            && u.password().is_none()
            && u.port().is_none()
            && u.path().starts_with("/oauth/")
    })
}
pub fn browser(s: &str) -> Result<(), String> {
    if !auth_allowed(s) {
        return Err("Codex вернул неожиданный адрес входа.".into());
    }
    #[cfg(target_os = "linux")]
    {
        thread::spawn({
            let mut child = Command::new("xdg-open")
                .arg(s)
                .spawn()
                .map_err(|e| e.to_string())?;
            move || {
                let _ = child.wait();
            }
        });
        Ok(())
    }
    #[cfg(windows)]
    {
        let wide: Vec<_> = s.encode_utf16().chain([0]).collect();
        let result = unsafe {
            windows_sys::Win32::UI::Shell::ShellExecuteW(
                std::ptr::null_mut(),
                std::ptr::null(),
                wide.as_ptr(),
                std::ptr::null(),
                std::ptr::null(),
                1,
            )
        };
        if result as isize <= 32 {
            Err("Не удалось открыть браузер.".into())
        } else {
            Ok(())
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn only_openai_oauth() {
        assert!(auth_allowed("https://auth.openai.com/oauth/authorize?x=1"));
        for s in [
            "https://auth.openai.com.evil.example/oauth/",
            "file:///test",
            "https://auth.openai.com@example.com/oauth/",
            "http://auth.openai.com/oauth/",
        ] {
            assert!(!auth_allowed(s))
        }
    }
    #[test]
    #[ignore = "requires bundled Codex engine"]
    fn real_engine() {
        let dir = PathBuf::from(env::var_os("NEXORA_ENGINE").unwrap());
        let base = env::temp_dir().join(uuid::Uuid::new_v4().to_string());
        let one = base.join("one");
        let two = base.join("two");
        let ctx = egui::Context::default();
        let a = Engine::spawn(&dir, &one, &base.join("work-a"), ctx.clone()).unwrap();
        let b = Engine::spawn(&dir, &two, &base.join("work-b"), ctx).unwrap();
        fn rpc(c: &Engine, id: u64, method: &str, params: Value) -> Value {
            c.send(json!({"id":id,"method":method,"params":params}));
            loop {
                let v = c.wait();
                if v["id"] == id {
                    assert!(v["error"].is_null(), "{method} {:?}", v["error"]);
                    return v["result"].clone();
                }
            }
        }
        for (c, path) in [(&a, &one), (&b, &two)] {
            let r = rpc(
                c,
                1,
                "initialize",
                json!({"clientInfo":{"name":"nexora-assist","version":env!("CARGO_PKG_VERSION")}}),
            );
            assert_eq!(
                fs::canonicalize(r["codexHome"].as_str().unwrap()).unwrap(),
                fs::canonicalize(path).unwrap()
            );
            c.send(json!({"method":"initialized"}));
            let r = rpc(c, 2, "account/read", json!({"refreshToken":false}));
            assert!(r["account"].is_null());
            let r = rpc(
                c,
                3,
                "thread/list",
                json!({"limit":100,"currentAccountOnly":true,"sortKey":"updated_at","sourceKinds":["appServer"]}),
            );
            assert!(r["data"].as_array().unwrap().is_empty());
        }
        let r = rpc(&a, 4, "account/login/start", json!({"type":"chatgpt"}));
        let url = r["authUrl"].as_str().unwrap();
        assert!(
            auth_allowed(url),
            "unexpected path: {:?}",
            url::Url::parse(url).unwrap().path()
        );
        assert_eq!(
            rpc(
                &a,
                5,
                "account/login/cancel",
                json!({"loginId":r["loginId"]})
            )["status"],
            "canceled"
        );
        assert!(rpc(&b, 6, "account/read", json!({"refreshToken":false}))["account"].is_null());
    }
}
