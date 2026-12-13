//! Task completion alerts contain no account names, prompts or project paths.
use eframe::{egui::Context, Frame};

fn summary(chat: bool, profile: usize) -> String {
    let result = if chat {
        "Ответ в чате готов"
    } else {
        "Задача Codex выполнена"
    };
    format!("{result} · Профиль {}", profile + 1)
}

#[derive(Default)]
pub struct Notifier {
    #[cfg(windows)]
    icon: Option<(isize, std::time::Instant)>,
}

#[cfg(any(target_os = "linux", test))]
fn linux_command(body: &str) -> std::process::Command {
    let mut command = std::process::Command::new("notify-send");
    command.args([
        "--app-name=Nexora Assist",
        "--icon=nexora-assist",
        "Nexora Assist",
        body,
    ]);
    command
}

#[cfg(test)]
#[test]
fn notification_text_is_generic() {
    let message = summary(false, 1);
    assert_eq!(message, "Задача Codex выполнена · Профиль 2");
    assert_eq!(summary(true, 0), "Ответ в чате готов · Профиль 1");
    let command = linux_command(&message);
    assert_eq!(command.get_program(), "notify-send");
    assert_eq!(command.get_args().last().unwrap(), message.as_str());
}

#[cfg(target_os = "linux")]
impl Notifier {
    pub fn show(&mut self, _: &Frame, chat: bool, profile: usize) {
        let body = summary(chat, profile);
        std::thread::spawn(move || {
            let _ = linux_command(&body).status();
        });
    }
    pub fn tick(&mut self, _: &Context) {}
}

#[cfg(windows)]
mod windows {
    use super::*;
    use raw_window_handle::{HasWindowHandle, RawWindowHandle};
    use std::time::{Duration, Instant};
    use windows_sys::Win32::UI::{Shell::*, WindowsAndMessaging::*};

    fn wide(target: &mut [u16], text: &str) {
        let max = target.len() - 1;
        for (out, ch) in target[..max].iter_mut().zip(text.encode_utf16()) {
            *out = ch;
        }
    }
    fn icon_data(hwnd: isize) -> NOTIFYICONDATAW {
        // Shell_NotifyIcon accepts a zero-initialized record with cbSize and icon identity.
        let mut data: NOTIFYICONDATAW = unsafe { std::mem::zeroed() };
        data.cbSize = std::mem::size_of::<NOTIFYICONDATAW>() as u32;
        data.hWnd = hwnd as _;
        data.uID = 1;
        data
    }
    impl Notifier {
        pub fn show(&mut self, frame: &Frame, chat: bool, profile: usize) {
            let Ok(handle) = frame.window_handle() else {
                return;
            };
            let RawWindowHandle::Win32(win) = handle.as_raw() else {
                return;
            };
            let hwnd = win.hwnd.get();
            let mut data = icon_data(hwnd);
            data.uFlags = NIF_ICON | NIF_TIP | NIF_INFO;
            data.dwInfoFlags = NIIF_INFO | NIIF_RESPECT_QUIET_TIME;
            wide(&mut data.szTip, "Nexora Assist");
            wide(&mut data.szInfoTitle, "Nexora Assist");
            wide(&mut data.szInfo, &summary(chat, profile));
            // Both the window icon and the system fallback are borrowed.
            unsafe {
                data.hIcon = SendMessageW(data.hWnd, WM_GETICON, ICON_SMALL2 as usize, 0) as HICON;
                if data.hIcon.is_null() {
                    data.hIcon = LoadIconW(std::ptr::null_mut(), IDI_APPLICATION);
                }
                if (self.icon.is_none() || Shell_NotifyIconW(NIM_MODIFY, &data) == 0)
                    && Shell_NotifyIconW(NIM_ADD, &data) == 0
                {
                    return;
                }
            }
            self.icon = Some((hwnd, Instant::now() + Duration::from_secs(30)));
        }
        pub fn tick(&mut self, ctx: &Context) {
            if let Some((_, deadline)) = self.icon {
                if let Some(delay) = deadline.checked_duration_since(Instant::now()) {
                    ctx.request_repaint_after(delay);
                } else {
                    self.remove();
                }
            }
        }
        fn remove(&mut self) {
            if let Some((hwnd, _)) = self.icon.take() {
                unsafe {
                    Shell_NotifyIconW(NIM_DELETE, &icon_data(hwnd));
                }
            }
        }
    }
    impl Drop for Notifier {
        fn drop(&mut self) {
            self.remove();
        }
    }
}
