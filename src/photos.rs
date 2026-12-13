use base64::{engine::general_purpose::STANDARD, Engine};
use eframe::egui::{ColorImage, Context, TextureHandle, TextureOptions};
use image::{DynamicImage, ImageDecoder, ImageFormat, ImageReader, RgbaImage};
use std::{
    io::Cursor,
    path::PathBuf,
    sync::{
        mpsc::{self, Receiver, TryRecvError},
        Arc, OnceLock,
    },
};

const MAX_FILES: usize = 4;
const MAX_INPUT: u64 = 32 * 1024 * 1024;
const MAX_PIXELS: u64 = 50_000_000;

// egui-winit consumes Ctrl+V on key-down, even for a non-text clipboard.
#[cfg(windows)]
thread_local! {
    pub(super) static PASTE: std::cell::Cell<bool> = const { std::cell::Cell::new(false) };
}
#[cfg(windows)]
pub fn watch_paste(message: *const std::ffi::c_void) -> bool {
    use windows_sys::Win32::UI::{
        Input::KeyboardAndMouse::{GetKeyState, VK_CONTROL, VK_V},
        WindowsAndMessaging::{MSG, WM_KEYDOWN},
    };
    // winit passes a pointer to the current MSG on the window thread.
    let msg = unsafe { &*message.cast::<MSG>() };
    if msg.message == WM_KEYDOWN
        && msg.wParam == VK_V as usize
        && msg.lParam & (1 << 30) == 0
        && unsafe { GetKeyState(VK_CONTROL as i32) } < 0
    {
        PASTE.set(true);
    }
    false
}
#[cfg(windows)]
pub fn paste_input(input: &mut eframe::egui::RawInput) {
    use eframe::egui::{Event, Key, Modifiers};
    if PASTE.replace(false)
        && input.focused
        && !input.events.iter().any(|e| matches!(e, Event::Paste(_)))
    {
        for pressed in [true, false] {
            input.events.push(Event::Key {
                key: Key::Paste,
                physical_key: None,
                pressed,
                repeat: false,
                modifiers: Modifiers::CTRL,
            });
        }
    }
}
pub struct Photo {
    pub name: String,
    pub url: String,
    pub thumb: TextureHandle,
}
#[derive(Default)]
pub struct Photos {
    pub files: Vec<Photo>,
    work: Option<Receiver<Result<Photo, String>>>,
}
enum Source {
    Path(PathBuf),
    Clipboard,
}
#[cfg(all(test, windows))]
thread_local! {
    pub(super) static TEST_CLIPBOARD: std::cell::Cell<Option<PathBuf>> = const { std::cell::Cell::new(None) };
}

fn clipboard_image(
    mut read: impl FnMut() -> Result<arboard::ImageData<'static>, arboard::Error>,
) -> Result<arboard::ImageData<'static>, arboard::Error> {
    // Screenshot tools may still own the clipboard when the shortcut arrives.
    for delay in [25, 50, 100] {
        match read() {
            Err(arboard::Error::ClipboardOccupied | arboard::Error::ContentNotAvailable) => {
                std::thread::sleep(std::time::Duration::from_millis(delay))
            }
            result => return result,
        }
    }
    read()
}
fn read_path(path: PathBuf) -> Result<(String, DynamicImage), String> {
    let name = path
        .file_name()
        .unwrap_or_default()
        .to_string_lossy()
        .to_string();
    let meta = path.metadata().map_err(|e| e.to_string())?;
    if !meta.is_file() || meta.len() > MAX_INPUT {
        return Err(format!("{name} · выберите файл до 32 МБ"));
    }
    let reader = ImageReader::open(path)
        .map_err(|e| e.to_string())?
        .with_guessed_format()
        .map_err(|e| e.to_string())?;
    let mut dec = reader
        .into_decoder()
        .map_err(|_| format!("{name} · нужен PNG, JPEG, BMP или WebP"))?;
    let (w, h) = dec.dimensions();
    if u64::from(w) * u64::from(h) > MAX_PIXELS || w == 0 || h == 0 {
        return Err("Слишком большое или пустое изображение".into());
    }
    let orientation = dec.orientation().ok();
    let mut img = DynamicImage::from_decoder(dec).map_err(|e| e.to_string())?;
    if let Some(o) = orientation {
        img.apply_orientation(o);
    }
    Ok((name, img))
}
fn encode((name, mut img): (String, DynamicImage), ctx: &Context) -> Result<Photo, String> {
    if img.width().max(img.height()) > 2400 {
        img = img.thumbnail(2400, 2400);
    }
    let mut data = Cursor::new(Vec::new());
    img.write_to(&mut data, ImageFormat::Png)
        .map_err(|e| e.to_string())?;
    let mut mime = "png";
    if data.get_ref().len() > 3 * 1024 * 1024 {
        data = Cursor::new(Vec::new());
        image::codecs::jpeg::JpegEncoder::new_with_quality(&mut data, 90)
            .encode_image(&img.to_rgb8())
            .map_err(|e| e.to_string())?;
        mime = "jpeg";
    }
    let url = format!(
        "data:image/{mime};base64,{}",
        STANDARD.encode(data.into_inner())
    );
    let thumb = thumbnail(img, ctx);
    Ok(Photo { name, url, thumb })
}
fn thumbnail(img: DynamicImage, ctx: &Context) -> TextureHandle {
    scaled_texture(img, ctx, 480, 320)
}
fn scaled_texture(img: DynamicImage, ctx: &Context, w: u32, h: u32) -> TextureHandle {
    let preview = img.thumbnail(w, h).into_rgba8();
    ctx.load_texture(
        "photo",
        ColorImage::from_rgba_unmultiplied(
            [preview.width() as usize, preview.height() as usize],
            preview.as_raw(),
        ),
        TextureOptions::LINEAR,
    )
}
pub type Preview = Arc<OnceLock<Option<TextureHandle>>>;
pub type Previews = std::collections::HashMap<String, Vec<Preview>>;

fn decode_preview(url: &str, ctx: &Context) -> Option<TextureHandle> {
    let (header, body) = url.split_once(',')?;
    if !matches!(header, "data:image/png;base64" | "data:image/jpeg;base64")
        || body.len() > (MAX_INPUT * 4 / 3 + 4) as usize
    {
        return None;
    }
    let bytes = STANDARD.decode(body).ok()?;
    let decoder = ImageReader::new(Cursor::new(bytes))
        .with_guessed_format()
        .ok()?
        .into_decoder()
        .ok()?;
    let (w, h) = decoder.dimensions();
    if w == 0 || h == 0 || u64::from(w) * u64::from(h) > MAX_PIXELS {
        return None;
    }
    Some(thumbnail(DynamicImage::from_decoder(decoder).ok()?, ctx))
}

enum ThumbnailSource {
    Data(String),
    Screenshot(PathBuf, String),
}
type Job = (
    std::sync::Weak<OnceLock<Option<TextureHandle>>>,
    ThumbnailSource,
);

fn project_image(root: &std::path::Path, name: &str, ctx: &Context) -> Option<TextureHandle> {
    let root = root.canonicalize().ok()?;
    let folder = root.join("screenshots");
    let file = folder.join(name).canonicalize().ok()?;
    if file.parent()? != folder {
        return None;
    }
    let (_, img) = read_path(file).ok()?;
    Some(scaled_texture(img, ctx, 1280, 900))
}

fn project_jobs(
    project: &std::path::Path,
    item: &serde_json::Value,
    previews: &mut Previews,
    jobs: &mut Vec<Job>,
) {
    use pulldown_cmark::{Event, Parser, Tag};
    let (Some(id), Some(text)) = (item["id"].as_str(), item["text"].as_str()) else {
        return;
    };
    if item["type"] != "agentMessage" || !text.contains("screenshots/") {
        return;
    }
    let mut images = Vec::new();
    for event in Parser::new(text) {
        let Event::Start(Tag::Image { dest_url, .. }) = event else {
            continue;
        };
        let Some(name) = dest_url.strip_prefix("screenshots/") else {
            continue;
        };
        // A single, portable filename. No URLs, absolute paths or parent traversal.
        if !name.starts_with("nexora-")
            || !name.ends_with(".png")
            || name.len() > 128
            || !name
                .bytes()
                .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'-' | b'_' | b'.'))
        {
            continue;
        }
        let slot = Preview::default();
        jobs.push((
            Arc::downgrade(&slot),
            ThumbnailSource::Screenshot(project.to_owned(), name.to_owned()),
        ));
        images.push(slot);
        if images.len() == MAX_FILES {
            break;
        }
    }
    if !images.is_empty() {
        previews.insert(id.to_owned(), images);
    }
}

pub fn agent_images(
    ctx: &Context,
    project: &std::path::Path,
    item: &serde_json::Value,
    previews: &mut Previews,
) {
    let mut jobs = Vec::new();
    project_jobs(project, item, previews, &mut jobs);
    run_jobs(ctx, jobs);
}

pub fn restore(
    ctx: &Context,
    previews: &mut Previews,
    result: &mut serde_json::Value,
    project: Option<&std::path::Path>,
) {
    let mut jobs = Vec::new();
    for turn in result["data"].as_array_mut().into_iter().flatten() {
        for item in turn["items"].as_array_mut().into_iter().flatten() {
            if let Some(root) = project {
                project_jobs(root, item, previews, &mut jobs);
            }
            if item["type"] != "userMessage" {
                continue;
            }
            let Some(id) = item["id"].as_str().map(str::to_owned) else {
                continue;
            };
            let mut images = Vec::new();
            for part in item["content"].as_array_mut().into_iter().flatten() {
                if !matches!(part["type"].as_str(), Some("image" | "localImage")) {
                    continue;
                }
                let slot = Preview::default();
                if let Some(serde_json::Value::String(url)) = part.get_mut("url") {
                    jobs.push((
                        Arc::downgrade(&slot),
                        ThumbnailSource::Data(std::mem::take(url)),
                    ));
                } else {
                    let _ = slot.set(None);
                }
                images.push(slot);
            }
            if !images.is_empty() {
                previews.insert(id, images);
            }
        }
    }
    run_jobs(ctx, jobs);
}
fn run_jobs(ctx: &Context, jobs: Vec<Job>) {
    if !jobs.is_empty() {
        let ctx = ctx.clone();
        std::thread::spawn(move || {
            for (slot, source) in jobs {
                if let Some(slot) = slot.upgrade() {
                    let image = match source {
                        ThumbnailSource::Data(url) => decode_preview(&url, &ctx),
                        ThumbnailSource::Screenshot(root, name) => {
                            project_image(&root, &name, &ctx)
                        }
                    };
                    let _ = slot.set(image);
                    ctx.request_repaint();
                }
            }
        });
    }
}
impl Photos {
    pub fn loading(&self) -> bool {
        self.work.is_some()
    }
    pub fn empty(&self) -> bool {
        self.files.is_empty() && !self.loading()
    }
    pub fn choose(&mut self, ctx: &Context) -> Result<(), String> {
        if let Some(paths) = rfd::FileDialog::new()
            .add_filter("Изображения", &["png", "jpg", "jpeg", "bmp", "webp"])
            .pick_files()
        {
            self.paths(ctx, paths)?;
        }
        Ok(())
    }
    pub fn paths(&mut self, ctx: &Context, paths: Vec<PathBuf>) -> Result<(), String> {
        self.start(ctx, paths.into_iter().map(Source::Path).collect(), false)
    }
    pub fn paste(&mut self, ctx: &Context, shortcut: bool) -> Result<(), String> {
        #[cfg(all(test, windows))]
        if let Some(path) = TEST_CLIPBOARD.take() {
            return self.paths(ctx, vec![path]);
        }
        self.start(ctx, vec![Source::Clipboard], shortcut)
    }
    fn start(&mut self, ctx: &Context, sources: Vec<Source>, shortcut: bool) -> Result<(), String> {
        if self.loading() {
            return Err("Дождитесь загрузки предыдущего вложения".into());
        }
        let free = MAX_FILES.saturating_sub(self.files.len());
        if sources.len() > free {
            return Err("Допускается до четырёх изображений".into());
        }
        let (send, recv) = mpsc::channel();
        self.work = Some(recv);
        let ctx = ctx.clone();
        std::thread::spawn(move || {
            for source in sources {
                let decoded = match source {
                    Source::Path(path) => read_path(path),
                    Source::Clipboard => (|| {
                        let mut clip = arboard::Clipboard::new().map_err(|e| e.to_string())?;
                        if let Ok(files) = clip.get().file_list() {
                            if !files.is_empty() {
                                if files.len() > free {
                                    return Err("Допускается до четырёх изображений".into());
                                }
                                drop(clip);
                                for path in files {
                                    let _ =
                                        send.send(read_path(path).and_then(|p| encode(p, &ctx)));
                                }
                                return Err(String::new());
                            }
                        }
                        if shortcut && clip.get_text().is_ok_and(|s| !s.is_empty()) {
                            return Err(String::new());
                        }
                        let data = clipboard_image(|| clip.get_image()).map_err(|_| {
                            if shortcut {
                                String::new()
                            } else {
                                "В буфере обмена нет изображения".to_owned()
                            }
                        })?;
                        if data.width.saturating_mul(data.height) > MAX_PIXELS as usize
                            || data.width == 0
                            || data.height == 0
                        {
                            return Err("Слишком большое или пустое изображение".to_string());
                        }
                        let img = RgbaImage::from_raw(
                            data.width as u32,
                            data.height as u32,
                            data.bytes.into_owned(),
                        )
                        .ok_or("Некорректное изображение")?;
                        Ok(("Снимок экрана".to_string(), DynamicImage::ImageRgba8(img)))
                    })(),
                };
                if send.send(decoded.and_then(|p| encode(p, &ctx))).is_err() {
                    return;
                }
                ctx.request_repaint();
            }
            drop(send);
            ctx.request_repaint();
        });
        Ok(())
    }
    pub fn poll(&mut self, err: &mut String) {
        if let Some(work) = &self.work {
            loop {
                match work.try_recv() {
                    Ok(Ok(photo)) => self.files.push(photo),
                    Ok(Err(reason)) => {
                        if !reason.is_empty() {
                            *err = reason;
                        }
                    }
                    Err(TryRecvError::Empty) => return,
                    Err(TryRecvError::Disconnected) => break,
                }
            }
            self.work = None;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn project_screenshot_links_are_scoped() {
        let mut images = Previews::new();
        let mut jobs = Vec::new();
        let item = serde_json::json!({"id":"agent","type":"agentMessage","text":"![1](https://example.com/screenshots/nexora-secret.png) ![2](screenshots/nexora-../../other.png) ![3](screenshots/private.png) `![4](screenshots/nexora-code.png)`"});
        project_jobs(std::path::Path::new("."), &item, &mut images, &mut jobs);
        assert!(jobs.is_empty());
    }
    #[test]
    fn retry_busy_clipboard_once() {
        let mut calls = 0;
        let data = clipboard_image(|| {
            calls += 1;
            if calls == 1 {
                return Err(arboard::Error::ClipboardOccupied);
            }
            Ok(arboard::ImageData {
                width: 1,
                height: 1,
                bytes: vec![0; 4].into(),
            })
        })
        .unwrap();
        assert_eq!((calls, data.width), (2, 1));
    }
    #[test]
    fn png_payload_does_not_send_filename() {
        let ctx = Context::default();
        let p = encode(
            ("private-name.png".into(), DynamicImage::new_rgba8(32, 32)),
            &ctx,
        )
        .unwrap();
        assert!(p.url.starts_with("data:image/png;base64,"));
        assert!(!p.url.contains("private-name"));
    }
}
