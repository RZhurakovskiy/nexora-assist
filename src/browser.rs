//! Embedded browser for web sites and local project previews.
use eframe::egui::{self, Context};
use raw_window_handle::HasWindowHandle;
use std::{
    path::Path,
    sync::mpsc::{self, Receiver},
};
#[cfg(windows)]
use wry::WebViewBuilderExtWindows;
use wry::{WebContext, WebView, WebViewBuilder};

pub fn configure() {
    #[cfg(target_os = "linux")]
    std::env::set_var("GDK_BACKEND", "x11");
    #[cfg(windows)]
    if let Ok(exe) = std::env::current_exe() {
        let folder = exe.with_file_name("browser");
        if folder.join("msedgewebview2.exe").is_file() {
            std::env::set_var("WEBVIEW2_BROWSER_EXECUTABLE_FOLDER", folder);
        }
    }
}
fn web_url(input: &str) -> Option<String> {
    let s = input.trim();
    if s.contains('\\') || s.chars().any(char::is_control) || s.starts_with('/') {
        return None;
    }
    let explicit = s.split(['?', '#']).next()?.contains("://");
    let raw = if explicit {
        s.to_owned()
    } else {
        format!("https://{s}")
    };
    let mut url = url::Url::parse(&raw).ok()?;
    if !matches!(url.scheme(), "http" | "https")
        || !url.username().is_empty()
        || url.password().is_some()
    {
        return None;
    }
    match url.host()? {
        url::Host::Domain("localhost") => {}
        url::Host::Ipv4(addr) if addr.is_loopback() => {}
        url::Host::Ipv6(addr) if addr.is_loopback() => {}
        url::Host::Ipv4(addr) if addr.is_unspecified() => url.set_host(Some("127.0.0.1")).ok()?,
        url::Host::Domain(host) if !explicit && !host.contains('.') => return None,
        _ => return Some(url.into()),
    }
    if !explicit {
        return web_url(&format!("http://{s}"));
    }
    Some(url.into())
}
// Only loopback addresses from project output may be opened after a launch.
fn local_url(input: &str) -> Option<String> {
    let address = web_url(input)?;
    let url = url::Url::parse(&address).ok()?;
    match url.host()? {
        url::Host::Domain("localhost") => Some(address),
        url::Host::Ipv4(ip) if ip.is_loopback() => Some(address),
        url::Host::Ipv6(ip) if ip.is_loopback() => Some(address),
        _ => None,
    }
}

fn requested_site(text: &str) -> Option<String> {
    let mut address = None;
    let mut words = text.split_whitespace();
    let verb = words.next()?.trim_end_matches(',').to_lowercase();
    if !matches!(verb.as_str(), "открой" | "откройте" | "перейди" | "open") {
        return None;
    }
    for word in words {
        let word = word.trim_end_matches([',', '.', '!']);
        match word.to_lowercase().as_str() {
            "сайт"
            | "страницу"
            | "ссылку"
            | "пожалуйста"
            | "на"
            | "в"
            | "браузере"
            | "встроенном"
            | "внутреннем" => continue,
            _ if address.is_none() => address = Some(web_url(word)?),
            _ => return None,
        }
    }
    address
}
fn link(text: &str) -> Option<String> {
    text.split_whitespace().rev().find_map(|token| {
        let start = token.rfind("http://").or_else(|| token.rfind("https://"))?;
        let raw = token[start..]
            .split(['\x1b', '\x60', '"', '\'', '<', '>'])
            .next()?
            .trim_end_matches(['.', ',', ')', ';', ':', '!']);
        local_url(raw)
    })
}
enum Event {
    Location(String),
    Title(String),
    Blocked,
}
struct Native {
    view: WebView,
    _context: WebContext,
    events: Receiver<Event>,
    bounds: wry::Rect,
    visible: bool,
}
#[derive(Default)]
pub struct Preview {
    pub open: bool,
    pub address: String,
    pub title: String,
    pub error: String,
    pub awaiting: bool,
    pub detected: String,
    pub area: Option<egui::Rect>,
    target: Option<String>,
    native: Option<Native>,
}
pub const DOTS_URL: &str = "https://chatgpt.com/dots/";

impl Preview {
    pub fn show_dots(&mut self) {
        self.open = true;
        if !self.loaded() {
            self.address = DOTS_URL.into();
            self.go();
        }
    }

    pub fn open_request(&mut self, text: &str) -> bool {
        if let Some(address) = requested_site(text) {
            self.address = address;
            self.go();
            return true;
        }
        false
    }
    pub fn observe(&mut self, text: &str) {
        if let Some(url) = link(text) {
            self.detected = url;
        }
    }
    pub fn finish_launch(&mut self, success: bool) {
        if std::mem::take(&mut self.awaiting) && success {
            if self.detected.is_empty() {
                self.error = "Адрес сервера не найден. Укажите его вручную.".into();
                self.open = true;
            } else {
                self.show_detected();
            }
        }
    }
    pub fn show_detected(&mut self) {
        self.open = true;
        if !self.detected.is_empty() {
            self.address.clone_from(&self.detected);
            self.go();
        }
    }
    pub fn go(&mut self) {
        if let Some(url) = web_url(&self.address) {
            self.address.clone_from(&url);
            self.target = Some(url);
            self.error.clear();
            self.open = true;
        } else {
            self.error = "Введите адрес сайта HTTP или HTTPS без логина и пароля".into();
        }
    }
    pub fn loaded(&self) -> bool {
        self.native.is_some()
    }
    pub fn navigate(&mut self, action: i8) {
        if let Some(n) = &self.native {
            let result = match action {
                -1 => n.view.go_back(),
                1 => n.view.go_forward(),
                _ => n.view.reload(),
            };
            if result.is_err() {
                self.error = "Не удалось перейти к странице".into();
            }
        }
    }
    pub fn sync(&mut self, host: &impl HasWindowHandle, ctx: &Context, dir: &Path, visible: bool) {
        let Some(area) = self.area.take().filter(|_| visible && self.open) else {
            if let Some(n) = self.native.as_mut().filter(|n| n.visible) {
                let _ = n.view.set_visible(false);
                n.visible = false;
            }
            return;
        };
        let scale = ctx.pixels_per_point();
        let bounds = wry::Rect {
            position: wry::dpi::PhysicalPosition::new(
                (area.left() * scale).round() as i32,
                (area.top() * scale).round() as i32,
            )
            .into(),
            size: wry::dpi::PhysicalSize::new(
                (area.width() * scale).round().max(1.) as u32,
                (area.height() * scale).round().max(1.) as u32,
            )
            .into(),
        };
        if let Some(url) = self.target.take() {
            if let Some(n) = &self.native {
                if let Err(e) = n.view.load_url(&url) {
                    self.error = e.to_string();
                }
            } else {
                let (tx, events) = mpsc::channel();
                let loc = tx.clone();
                let title = tx.clone();
                let repaint = ctx.clone();
                let paint = ctx.clone();
                let wake = ctx.clone();
                #[cfg(target_os = "linux")]
                if let Err(e) = gtk::init() {
                    self.error = format!("Для встроенного браузера нужен X11 или XWayland. {e}");
                    return;
                }
                let mut context = WebContext::new(Some(dir.to_owned()));
                let builder = WebViewBuilder::new_with_web_context(&mut context);
                #[cfg(windows)]
                let builder = builder
                    .with_default_context_menus(false)
                    .with_browser_accelerator_keys(false);
                let view = builder
                    .with_bounds(bounds)
                    .with_url(&url)
                    .with_focused(false)
                    .with_incognito(true)
                    .with_general_autofill_enabled(false)
                    .with_new_window_req_handler(|_, _| wry::NewWindowResponse::Deny)
                    .with_permission_handler(|_| wry::PermissionResponse::Deny)
                    .with_download_started_handler(|_, _| false)
                    .with_navigation_handler(move |candidate| {
                        let allowed = web_url(&candidate).is_some();
                        if !allowed {
                            let _ = tx.send(Event::Blocked);
                            wake.request_repaint();
                        }
                        allowed
                    })
                    .with_document_title_changed_handler(move |text| {
                        let _ = title.send(Event::Title(text));
                        paint.request_repaint();
                    })
                    .with_on_page_load_handler(move |_, url| {
                        if let Some(addr) = web_url(&url) {
                            let _ = loc.send(Event::Location(addr));
                            repaint.request_repaint();
                        }
                    })
                    .build_as_child(host);
                match view {
                    Ok(view) => {
                        self.native = Some(Native {
                            view,
                            _context: context,
                            events,
                            bounds,
                            visible: true,
                        })
                    }
                    Err(e) => self.error = format!("Не удалось открыть встроенный браузер. {e}"),
                }
            }
            ctx.request_repaint();
        }
        if let Some(n) = &mut self.native {
            if n.bounds != bounds {
                let _ = n.view.set_bounds(bounds);
                n.bounds = bounds;
            }
            if !n.visible {
                let _ = n.view.set_visible(true);
                n.visible = true;
            }
            for event in n.events.try_iter() {
                match event {
                    Event::Location(url) => self.address = url,
                    Event::Title(title) => self.title = title,
                    Event::Blocked => {
                        self.error = "Переход заблокирован. Разрешены только HTTP и HTTPS".into()
                    }
                }
                ctx.request_repaint();
            }
        }
    }
}
#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn dots_opens_the_official_site_without_a_project_launch() {
        let mut dots = Preview::default();
        dots.show_dots();
        assert!(dots.open && !dots.awaiting);
        assert_eq!(dots.target.as_deref(), Some("https://chatgpt.com/dots/"));
    }
    #[test]
    fn web_navigation() {
        for (input, expected) in [
            ("example.com", "https://example.com/"),
            (
                "https://www.rust-lang.org/learn",
                "https://www.rust-lang.org/learn",
            ),
            ("http://example.org/a", "http://example.org/a"),
            ("localhost:443", "http://localhost:443/"),
            (
                "example.org/?next=http://localhost",
                "https://example.org/?next=http://localhost",
            ),
        ] {
            let mut p = Preview::default();
            p.address = input.into();
            p.go();
            assert_eq!(p.target.as_deref(), Some(expected));
        }
        for input in [
            "file:///C:/test",
            "javascript:alert(1)",
            "https://user@example.com",
            "ftp://example.com",
            "data:text/html,test",
        ] {
            assert!(web_url(input).is_none());
        }
        assert!(link("https://example.org").is_none());
        assert!(requested_site("Не открывай https://example.org").is_none());
        assert!(requested_site("Открой example.org и сравни цены").is_none());
    }
    #[test]
    fn preview_addresses_and_server_detection() {
        for denied in [
            "file:///C:/test",
            "https://example.com",
            "http://localhost.example.com",
            "http://localhost@example.com",
            "https://user@localhost/",
            "javascript:alert(1)",
            "http://192.168.1.1:8000",
        ] {
            assert!(local_url(denied).is_none());
        }
        assert_eq!(
            local_url("localhost:5173").unwrap(),
            "http://localhost:5173/"
        );
        assert_eq!(
            local_url("http://[::1]:8000/index").unwrap(),
            "http://[::1]:8000/index"
        );
        let mut p = Preview::default();
        p.observe("Local: http://0.0.0.0:5173/\x1b[0m");
        assert!(!p.open);
        assert_eq!(p.detected, "http://127.0.0.1:5173/");
        p.awaiting = true;
        p.observe("Готово [сайт](http://localhost:3123/app).");
        p.finish_launch(true);
        assert!(p.open);
        assert_eq!(p.address, "http://localhost:3123/app");
    }
}
