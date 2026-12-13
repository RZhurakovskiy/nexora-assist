use base64::{engine::general_purpose::STANDARD, Engine};
use eframe::egui::{ColorImage, Context, TextureHandle, TextureOptions};
use image::{DynamicImage, ImageDecoder, ImageFormat, ImageReader, RgbaImage};
use std::{
    io::Cursor,
    path::PathBuf,
    sync::mpsc::{self, Receiver, TryRecvError},
};

const MAX_FILES: usize = 4;
const MAX_INPUT: u64 = 32 * 1024 * 1024;
const MAX_PIXELS: u64 = 50_000_000;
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
    let preview = img.thumbnail(144, 112).into_rgba8();
    let thumb = ctx.load_texture(
        "photo",
        ColorImage::from_rgba_unmultiplied(
            [preview.width() as usize, preview.height() as usize],
            preview.as_raw(),
        ),
        TextureOptions::LINEAR,
    );
    Ok(Photo { name, url, thumb })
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
                        let data = clip.get_image().map_err(|_| {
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
