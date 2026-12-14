use crate::{markdown, theme::Palette};
use eframe::egui::*;
use serde_json::{json, Value};
use std::{
    io::Write,
    os::windows::process::CommandExt,
    process::{Command, Stdio},
    thread::{self, JoinHandle},
    time::{Duration, Instant},
};

// Use the same panel without opening a second profile or a Codex session.
pub fn run() -> Result<(), String> {
    struct DotView(Panel);
    impl eframe::App for DotView {
        fn update(&mut self, ctx: &Context, _: &mut eframe::Frame) {
            CentralPanel::default()
                .frame(
                    Frame::new()
                        .fill(Palette::of(ctx.style().visuals.dark_mode).bg)
                        .inner_margin(20),
                )
                .show(ctx, |ui| self.0.render(ui));
            if !self.0.open {
                ctx.send_viewport_cmd(ViewportCommand::Close);
            }
        }
    }
    let options = eframe::NativeOptions {
        viewport: ViewportBuilder::default()
            .with_inner_size([850., 720.])
            .with_min_inner_size([540., 420.])
            .with_icon(crate::spark()),
        ..Default::default()
    };
    eframe::run_native(
        "Nexora Assist · Dot",
        options,
        Box::new(|cc| {
            crate::ui::setup(&cc.egui_ctx, Default::default());
            let mut panel = Panel::default();
            panel.standalone = true;
            panel.show();
            Ok(Box::new(DotView(panel)))
        }),
    )
    .map_err(|e| e.to_string())
}

fn bridge(request: Option<Value>) -> Result<Value, String> {
    let script = std::env::current_exe()
        .map_err(|e| e.to_string())?
        .with_file_name("Nexora-Dot.ps1");
    if !script.is_file() {
        return Err("Рядом с Nexora Assist отсутствует Nexora-Dot.ps1".into());
    }
    let shell = std::path::PathBuf::from(std::env::var_os("SystemRoot").ok_or("Нет SystemRoot")?)
        .join(r"System32\WindowsPowerShell\v1.0\powershell.exe");
    let mut cmd = Command::new(shell);
    cmd.args(["-NoProfile", "-STA", "-NonInteractive", "-File"])
        .arg(script);
    if request.is_some() {
        cmd.arg("-Send");
    }
    let mut child = cmd
        .creation_flags(0x08000000)
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::null())
        .spawn()
        .map_err(|e| e.to_string())?;
    if let Some(data) = request {
        child
            .stdin
            .take()
            .ok_or("Нет канала ввода")?
            .write_all(data.to_string().as_bytes())
            .map_err(|e| e.to_string())?;
    }
    let output = child.wait_with_output().map_err(|e| e.to_string())?;
    let data: Value = serde_json::from_slice(&output.stdout)
        .map_err(|_| "Не удалось связаться с Dot. Проверьте запуск сценариев PowerShell.")?;
    match data["error"].as_str() {
        Some(message) => Err(message.to_owned()),
        None => Ok(data),
    }
}

#[derive(Default)]
pub struct Panel {
    pub open: bool,
    standalone: bool,
    data: Value,
    draft: String,
    error: String,
    sending: bool,
    next: Option<Instant>,
    task: Option<JoinHandle<Result<Value, String>>>,
}

impl Panel {
    pub fn show(&mut self) {
        self.open = true;
        self.data = Value::Null;
        self.next = None;
    }

    fn start(&mut self, ctx: &Context, send: bool) {
        if self.task.is_some() {
            return;
        }
        let payload = send.then(|| json!({"key":self.data["key"],"text":self.draft.trim()}));
        self.sending = send;
        let ctx = ctx.clone();
        self.task = Some(thread::spawn(move || {
            let result = bridge(payload);
            ctx.request_repaint();
            result
        }));
    }

    fn poll(&mut self, ctx: &Context) {
        if self.task.as_ref().is_some_and(JoinHandle::is_finished) {
            let result = self
                .task
                .take()
                .unwrap()
                .join()
                .unwrap_or_else(|_| Err("Ошибка подключения к Dot".into()));
            let sent = std::mem::take(&mut self.sending);
            self.next = Some(Instant::now() + Duration::from_secs(5));
            match result {
                Ok(data) if sent && data["sent"] == true => {
                    self.draft.clear();
                    self.error.clear();
                    self.next = None;
                }
                Ok(data) if !sent => {
                    self.data = data;
                    self.error.clear();
                }
                other => {
                    self.data = Value::Null;
                    self.error = other
                        .err()
                        .unwrap_or_else(|| "Проверьте отправку в Dot".into());
                    self.next = Some(Instant::now() + Duration::from_secs(12));
                }
            }
        }
        if self.task.is_none() && self.next.is_none_or(|t| t <= Instant::now()) {
            self.start(ctx, false);
        }
        ctx.request_repaint_after(Duration::from_millis(if self.task.is_some() {
            250
        } else {
            900
        }));
    }

    pub fn render(&mut self, ui: &mut Ui) {
        self.poll(ui.ctx());
        let p = Palette::ui(ui);
        let connected = self.data["key"].is_string();
        let activity = self.data["activity"]
            .as_str()
            .unwrap_or_default()
            .to_owned();
        ui.horizontal(|ui| {
            let (rect, _) = ui.allocate_exact_size(vec2(42., 42.), Sense::hover());
            let center = rect.center();
            ui.painter().circle_filled(center, 20., p.selected);
            let moving =
                self.sending || !activity.is_empty() || (!connected && self.task.is_some());
            let phase = if moving {
                ui.ctx().request_repaint_after(Duration::from_millis(40));
                ui.input(|i| i.time as f32 * 5.)
            } else {
                0.
            };
            for i in -1..=1 {
                let dy = if moving {
                    (phase + i as f32).sin() * 3.
                } else {
                    0.
                };
                ui.painter()
                    .circle_filled(center + vec2(i as f32 * 8., dy), 2.8, p.accent);
            }
            ui.vertical(|ui| {
                ui.label(RichText::new("Dot").strong().size(19.));
                let status = if self.sending {
                    "Отправляю…"
                } else if !activity.is_empty() {
                    &activity
                } else if connected {
                    "ChatGPT для Windows · лимиты OpenAI Dot"
                } else if self.task.is_some() {
                    "Подключаюсь…"
                } else {
                    "Нет связи с приложением"
                };
                ui.label(RichText::new(status).size(13.).color(p.dim));
            });
            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                if !self.standalone && ui.button("К чату").clicked() {
                    self.open = false;
                }
                if ui
                    .add_enabled(self.task.is_none(), Button::new("Обновить"))
                    .clicked()
                {
                    self.next = None;
                }
            });
        });
        ui.add_space(8.);
        ui.separator();
        let pad = ((ui.available_width() - 780.) / 2.).max(0.) as i8;
        TopBottomPanel::bottom(ui.id().with("dot-input"))
            .show_separator_line(false)
            .frame(Frame::new().inner_margin(Margin::symmetric(pad, 8)))
            .show_inside(ui, |ui| {
                if !self.error.is_empty() {
                    ui.colored_label(p.warn, &self.error);
                }
                let blocked = self.data["busy"] == true;
                if blocked {
                    ui.colored_label(p.warn, "В Dot уже есть черновик. Завершите его в ChatGPT.");
                }
                Frame::new()
                    .fill(p.card)
                    .stroke(Stroke::new(1_f32, p.line))
                    .corner_radius(18)
                    .inner_margin(14)
                    .show(ui, |ui| {
                        let edit = ui.add_enabled(
                            !self.sending,
                            TextEdit::multiline(&mut self.draft)
                                .frame(false)
                                .desired_rows(2)
                                .desired_width(f32::INFINITY)
                                .hint_text("Напишите Dot или поручите задачу помощникам…"),
                        );
                        let allowed = connected
                            && !blocked
                            && self.task.is_none()
                            && !self.draft.trim().is_empty();
                        ui.horizontal(|ui| {
                            ui.label(RichText::new("Ctrl + Enter").size(12.).color(p.dim));
                            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                                let button =
                                    Button::new(RichText::new("Отправить").color(Color32::WHITE))
                                        .fill(p.primary)
                                        .corner_radius(16)
                                        .min_size(vec2(114., 34.));
                                if ui.add_enabled(allowed, button).clicked()
                                    || (allowed
                                        && edit.has_focus()
                                        && ui.input_mut(|i| {
                                            i.consume_key(Modifiers::CTRL, Key::Enter)
                                        }))
                                {
                                    self.start(ui.ctx(), true);
                                }
                            });
                        });
                    });
            });
        Frame::new()
            .inner_margin(Margin::symmetric(pad, 8))
            .show(ui, |ui| {
                ScrollArea::vertical()
                    .stick_to_bottom(true)
                    .auto_shrink([false, false])
                    .show(ui, |ui| {
                        if let Some(rows) = self.data["rows"].as_array() {
                            for (n, row) in rows.iter().enumerate() {
                                let author = row["Author"].as_str().unwrap_or_default();
                                let text = row["Text"].as_str().unwrap_or_default();
                                ui.push_id(n, |ui| {
                                    if author.eq_ignore_ascii_case("dot") {
                                        ui.label(RichText::new("Dot").strong().color(p.accent));
                                        markdown::show(ui, text, false);
                                    } else {
                                        ui.with_layout(Layout::right_to_left(Align::Min), |ui| {
                                            Frame::new()
                                                .fill(p.card)
                                                .corner_radius(16)
                                                .inner_margin(13)
                                                .show(ui, |ui| {
                                                    ui.set_max_width(ui.available_width() * 0.8);
                                                    ui.vertical(|ui| markdown::plain(ui, text));
                                                });
                                        });
                                    }
                                    ui.add_space(18.);
                                });
                            }
                        } else {
                            ui.vertical_centered(|ui| {
                                ui.add_space(ui.available_height() * 0.3);
                                ui.heading("Откройте Dot в ChatGPT для Windows");
                                ui.label("Оставьте вкладку Dot выбранной. Окно можно свернуть.");
                            });
                        }
                    });
            });
    }
}
