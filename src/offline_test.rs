//! Integration test with real Codex processes and two local model fixtures.
//! No browser, API keys, or ChatGPT sessions are used.
use super::*;
use std::io::{BufRead, BufReader, Write};
use std::net::TcpListener;
use std::thread;
use std::time::{Duration, Instant};

fn fixture(root: &std::path::Path, answer: &'static str, ctx: &Context) -> Session {
    let p = Profile::new();
    let home = p.home(root);
    fs::create_dir_all(&home).unwrap();
    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    let port = listener.local_addr().unwrap().port();
    fs::write(
        home.join("config.toml"),
        format!(
            r#"
model_provider = "nexora_test"
model = "test"
[model_providers.nexora_test]
name = "Nexora Test"
base_url = "http://127.0.0.1:{port}/v1"
wire_api = "responses"
requires_openai_auth = false
"#
        ),
    )
    .unwrap();
    thread::spawn(move || {
        let (mut socket, _) = listener.accept().unwrap();
        let mut reader = BufReader::new(&socket);
        let mut buf = String::new();
        loop {
            let n = reader.read_line(&mut buf).unwrap();
            assert!(n > 0);
            if buf.ends_with("\r\n\r\n") {
                break;
            }
        }
        assert!(buf.starts_with("POST /v1/responses "));
        let len = buf
            .lines()
            .find_map(|s| {
                s.to_lowercase()
                    .strip_prefix("content-length: ")
                    .map(|s| s.parse::<usize>().unwrap())
            })
            .unwrap();
        let mut body = vec![0; len];
        std::io::Read::read_exact(&mut reader, &mut body).unwrap();
        let body = String::from_utf8_lossy(&body);
        if answer == SCREEN_REPLY {
            assert!(body.contains("Покажи скриншот проекта"));
            assert!(body.contains("screenshots/nexora-"));
        } else {
            assert!(body.contains(answer));
        }
        thread::sleep(Duration::from_millis(220));
        socket
            .write_all(
                b"HTTP/1.1 200 OK\r\nContent-Type: text/event-stream\r\nConnection: close\r\n\r\n",
            )
            .unwrap();
        use serde_json::json;
        for data in [
            json!({"type":"response.created","response":{"id":"resp_1"}}),
            json!({"type":"response.output_item.added","item":{"type":"message","id":"msg_1","role":"assistant","content":[]}}),
            json!({"type":"response.output_text.delta","delta":"nexora_"}),
            json!({"type":"response.output_text.delta","delta":&answer[7..]}),
            json!({"type":"response.output_item.done","item":{"type":"message","id":"msg_1","role":"assistant","content":[{"type":"output_text","text":answer}]}}),
            json!({"type":"response.completed","response":{"id":"resp_1","status":"completed"}}),
        ] {
            write!(socket, "data: {data}\n\n").unwrap();
            if data["delta"] == "nexora_" {
                socket.flush().unwrap();
                thread::sleep(Duration::from_millis(360));
            }
        }
    });
    let mut t = Session::new(p);
    t.boot(root, ctx, false);
    t
}

fn until(tabs: &mut [Session], ctx: &Context, predicate: impl Fn(&Session) -> bool) {
    let start = Instant::now();
    loop {
        for t in tabs.iter_mut() {
            t.poll(ctx);
            t.photos.poll(&mut t.error);
            assert!(t.error.is_empty(), "{}", t.error);
        }
        if tabs.iter().all(&predicate) {
            return;
        }
        assert!(start.elapsed() < Duration::from_secs(20), "engine timeout");
        thread::sleep(Duration::from_millis(10));
    }
}

const SCREEN_REPLY: &str = "nexora_preview ![Окно](screenshots/nexora-window.png)";
#[test]
#[ignore = "requires bundled Codex engine"]
fn project_screenshot_live_and_reopened() {
    let ctx = Context::default();
    let root = std::env::temp_dir().join(Uuid::new_v4().to_string());
    let project = root.join("sample");
    fs::create_dir_all(project.join("screenshots")).unwrap();
    fs::copy(
        "assets/spark-128.png",
        project.join("screenshots/nexora-window.png"),
    )
    .unwrap();
    let mut t = fixture(&root, SCREEN_REPLY, &ctx);
    until(std::slice::from_mut(&mut t), &ctx, |t| {
        t.state == State::Offline
    });
    t.state = State::Ready;
    t.set_project(project);
    t.draft = "Покажи скриншот проекта".into();
    t.submit();
    for reopen in [false, true] {
        if reopen {
            let id = t.thread.clone();
            t.choose(String::new());
            assert!(t.thumbnails.is_empty());
            t.choose(id);
        }
        until(std::slice::from_mut(&mut t), &ctx, |t| {
            !t.busy
                && t.thumbnails
                    .values()
                    .flatten()
                    .all(|slot| slot.get().is_some())
        });
        let message = t
            .messages
            .iter()
            .find(|m| m["type"] == "agentMessage")
            .unwrap();
        let image = &t.thumbnails[message["id"].as_str().unwrap()][0];
        assert!(image.get().unwrap().is_some());
    }
}
#[test]
#[ignore = "requires bundled Codex engine"]
fn two_parallel_turns_and_history() {
    let ctx = Context::default();
    let root = std::env::temp_dir().join(Uuid::new_v4().to_string());
    let mut d = Desk::new(&ctx, root.clone(), Index::default());
    let tags = ["nexora_blue", "nexora_green"];
    d.tabs = tags
        .into_iter()
        .map(|tag| fixture(&root, tag, &ctx))
        .collect();
    until(&mut d.tabs, &ctx, |t| t.state == State::Offline);
    for (t, tag) in d.tabs.iter_mut().zip(tags) {
        // The local model does not use a ChatGPT identity.
        t.state = State::Ready;
        t.switch_mode(tag == tags[1]);
        t.photos
            .paths(&ctx, vec!["assets/spark-128.png".into()])
            .unwrap();
        until(std::slice::from_mut(t), &ctx, |t| !t.photos.loading());
        assert_eq!(t.photos.files.len(), 1);
        t.draft = tag.into();
        t.submit();
        assert_eq!(t.thumbnails.len(), 1);
        assert_eq!(t.messages[0]["content"][0]["text"], tag);
        assert!(t.turn.is_empty());
    }
    d.select(1, &ctx);
    assert!(d.tabs.iter().all(|t| t.busy));
    let mut streamed = [false; 2];
    let begin = Instant::now();
    loop {
        for (i, t) in d.tabs.iter_mut().enumerate() {
            t.poll(&ctx);
            assert!(t.error.is_empty(), "{}", t.error);
            streamed[i] |= t.busy
                && t.messages
                    .iter()
                    .any(|m| m["type"] == "agentMessage" && m["text"] == "nexora_");
        }
        if d.tabs.iter().all(|t| !t.busy && !t.threads.is_empty()) {
            break;
        }
        assert!(begin.elapsed() < Duration::from_secs(20), "engine timeout");
        thread::sleep(Duration::from_millis(10));
    }
    assert_eq!(streamed, [true, true]);
    for t in &d.tabs {
        let message = t
            .messages
            .iter()
            .find(|m| m["type"] == "userMessage")
            .unwrap();
        assert!(t.thumbnails[message["id"].as_str().unwrap()][0]
            .get()
            .unwrap()
            .is_some());
        assert_eq!(
            t.messages
                .iter()
                .filter(|v| v["type"] == "userMessage")
                .count(),
            1
        );
        assert_eq!(
            t.messages
                .iter()
                .filter(|v| v["type"] == "agentMessage")
                .count(),
            1
        );
    }
    assert_ne!(d.tabs[0].thread, d.tabs[1].thread);
    for t in &mut d.tabs {
        assert_eq!(t.threads.len(), 1);
        assert_eq!(t.threads[0]["id"], t.thread);
        assert_eq!(t.is_chat(&t.threads[0]), t.p.chat);
        let id = t.thread.clone();
        t.choose(String::new());
        t.choose(id);
    }
    until(&mut d.tabs, &ctx, |t| !t.busy);
    for i in [0, 1] {
        d.select(i, &ctx);
        let messages = &d.tabs[d.active].messages;
        assert!(messages
            .iter()
            .any(|m| m["type"] == "agentMessage" && m["text"] == tags[i]));
        assert!(!messages.iter().any(|m| m["text"] == tags[1 - i]));
    }

    // The active account can read a different profile without changing either thread.
    d.select(1, &ctx);
    let source = d.tabs[0].thread.clone();
    let target = d.tabs[1].thread.clone();
    d.visit(0, false, source.clone(), &ctx);
    until(&mut d.tabs, &ctx, |t| !t.shared.loading());
    assert_eq!(d.active, 1);
    assert_eq!(d.tabs[0].thread, source);
    assert_eq!(d.tabs[1].thread, target);
    assert!(d.tabs[0].shared.text.contains(tags[0]));
    assert!(!d.tabs[0].shared.text.contains(tags[1]));
    d.end_reading();
    // Close both engine processes, then reopen from only the saved profile metadata.
    d.save();
    drop(d);
    let index: Index =
        serde_json::from_slice(&fs::read(root.join("profiles.json")).unwrap()).unwrap();
    let mut sessions: Vec<_> = index.profiles.into_iter().map(Session::new).collect();
    for t in &mut sessions {
        t.boot(&root, &ctx, false);
    }
    until(&mut sessions, &ctx, |t| t.state == State::Offline);
    for t in &mut sessions {
        t.state = State::Ready;
        t.restore_chat();
        assert!(t.busy);
    }
    until(&mut sessions, &ctx, |t| !t.busy);
    until(&mut sessions, &ctx, |t| {
        t.thumbnails
            .values()
            .flatten()
            .all(|slot| slot.get().is_some())
    });
    for (i, t) in sessions.iter().enumerate() {
        let message = t
            .messages
            .iter()
            .find(|m| m["type"] == "userMessage")
            .unwrap();
        let slot = &t.thumbnails[message["id"].as_str().unwrap()][0];
        assert!(slot.get().unwrap().is_some());
        assert_eq!(t.p.chat, i == 1);
        assert!(t
            .messages
            .iter()
            .any(|m| m["type"] == "agentMessage" && m["text"] == tags[i]));
        assert!(!t.messages.iter().any(|m| m["text"] == tags[1 - i]));
    }
}
#[test]
#[ignore = "requires bundled Codex engine"]
fn ten_profiles_read_and_continue() {
    let root = std::env::temp_dir().join(Uuid::new_v4().to_string());
    let ctx = Context::default();
    let mut d = Desk::new(&ctx, root.clone(), Index::default());
    let tags = [
        "nexora_0", "nexora_1", "nexora_2", "nexora_3", "nexora_4", "nexora_5", "nexora_6",
        "nexora_7", "nexora_8", "nexora_9",
    ];
    for tag in tags {
        d.tabs.push(fixture(&root, tag, &ctx));
    }
    until(&mut d.tabs, &ctx, |t| t.state == State::Offline);
    for (i, t) in d.tabs.iter_mut().enumerate() {
        t.state = State::Ready;
        t.draft = tags[i].into();
        t.submit();
    }
    until(&mut d.tabs, &ctx, |t| !t.busy && !t.threads.is_empty());
    for (i, tag) in tags.iter().enumerate() {
        d.select(i, &ctx);
        let t = &d.tabs[i];
        assert_eq!(t.threads.len(), 1);
        assert!(t
            .messages
            .iter()
            .any(|m| m["type"] == "agentMessage" && m["text"] == *tag));
    }
    let id = d.tabs[0].thread.clone();
    d.visit(0, false, id.clone(), &ctx);
    until(&mut d.tabs, &ctx, |t| !t.shared.loading());
    assert_eq!(d.active, 9);
    assert!(d.tabs[0].shared.text.contains(tags[0]));
    d.tabs[9].draft = "keep".into();
    d.copy_context();
    assert_eq!(d.tabs[9].draft, "keep");
    d.tabs[9].draft.clear();
    d.tabs[9].set_access(true);
    d.copy_context();
    assert!(d.tabs[9].draft.contains(tags[0]));
    assert!(d.tabs[9].thread.is_empty());
    assert!(!d.tabs[9].busy && !d.tabs[9].full_access);
    assert_eq!(d.tabs[0].thread, id);
    assert!(d.reading.is_none());
}
