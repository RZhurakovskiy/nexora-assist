use super::*;
use serde_json::Value;
use session::{s, ChatAction};

use theme::{Appearance, Palette};

fn font(size: f32) -> FontId {
    FontId::proportional(size)
}
fn bold(size: f32) -> FontId {
    FontId::new(size, FontFamily::Name("bold".into()))
}
fn icon_for(windows: &'static str, other: &'static str) -> &'static str {
    if cfg!(windows) {
        windows
    } else {
        other
    }
}
fn symbol(size: f32) -> FontId {
    FontId::new(size, FontFamily::Name("icons".into()))
}
fn label(text: impl Into<String>, size: f32, color: Color32) -> RichText {
    RichText::new(text).size(size).color(color)
}
fn title(text: impl Into<String>, size: f32) -> RichText {
    RichText::new(text).font(bold(size))
}
fn short(st: &str, max: usize) -> String {
    let mut t = st.replace(['\r', '\n'], " ");
    if let Some((i, _)) = t.char_indices().nth(max) {
        t.truncate(i);
        t.push('…');
    }
    t
}
pub fn setup(ctx: &Context, face: theme::Typeface) {
    let (body, heading) = face.files();
    let mut fonts = FontDefinitions::default();
    #[cfg(windows)]
    let dir =
        PathBuf::from(std::env::var_os("WINDIR").unwrap_or("C:\\Windows".into())).join("Fonts");
    #[cfg(not(windows))]
    let dir = PathBuf::from("/usr/share/fonts/truetype/dejavu");
    for (name, file, family) in [
        ("body", body, FontFamily::Proportional),
        ("bold", heading, FontFamily::Name("bold".into())),
        ("icons", "segmdl2.ttf", FontFamily::Name("icons".into())),
        ("code", "consola.ttf", FontFamily::Monospace),
    ] {
        let file = if cfg!(windows) {
            file
        } else {
            match name {
                "code" => "DejaVuSansMono.ttf",
                "bold" | "body" => file,
                _ => "DejaVuSans.ttf",
            }
        };
        let keys = fonts.families.entry(family).or_default();
        if let Ok(b) = fs::read(dir.join(file)) {
            fonts
                .font_data
                .insert(name.into(), FontData::from_owned(b).into());
            keys.insert(0, name.into());
        }
        if keys.is_empty() {
            keys.push("Ubuntu-Light".into());
        }
    }
    // Named families do not inherit egui's built-in fallback stack.
    let mut fallback = fonts.families[&FontFamily::Proportional].clone();
    for (name, file) in [
        ("symbols", "seguisym.ttf"),
        ("emoji", "seguiemj.ttf"),
        ("math", "cambria.ttc"),
    ] {
        if let Ok(bytes) = fs::read(dir.join(file)) {
            fonts
                .font_data
                .insert(name.into(), FontData::from_owned(bytes).into());
            fallback.push(name.into());
        }
    }
    for family in fonts.families.values_mut() {
        for name in &fallback {
            if !family.contains(name) {
                family.push(name.clone());
            }
        }
    }
    ctx.set_fonts(fonts);
    theme::install(ctx);
}
fn mark(p: &Painter, c: Pos2, r: f32) {
    let key = Id::new("nexora-logo");
    let icon = p
        .ctx()
        .data(|d| d.get_temp::<TextureHandle>(key))
        .unwrap_or_else(|| {
            let pixels = spark().rgba;
            let icon = p.ctx().load_texture(
                "nexora",
                ColorImage::from_rgba_unmultiplied([128, 128], &pixels),
                TextureOptions::LINEAR,
            );
            p.ctx().data_mut(|d| d.insert_temp(key, icon.clone()));
            icon
        });
    p.image(
        icon.id(),
        Rect::from_center_size(c, Vec2::splat(2. * r)),
        Rect::from_min_max(pos2(0., 0.), pos2(1., 1.)),
        Color32::WHITE,
    );
}

fn remaining(window: &Value) -> Option<f32> {
    window["usedPercent"]
        .as_f64()
        .map(|u| (100. - u).clamp(0., 100.) as f32)
}
fn percent(left: f32) -> String {
    if left > 0. && left < 1. {
        "<1%".into()
    } else if left > 99. && left < 100. {
        ">99%".into()
    } else {
        format!("{left:.0}%")
    }
}
fn duration_label(window: &Value, fallback: &str) -> String {
    match window["windowDurationMins"].as_i64() {
        Some(300) => "5 часов".into(),
        Some(10080) => "Неделя".into(),
        Some(n) if n > 0 && n % 1440 == 0 => format!("{} дн.", n / 1440),
        Some(n) if n > 0 && n % 60 == 0 => format!("{} ч", n / 60),
        Some(n) if n > 0 => format!("{n} мин"),
        _ => fallback.into(),
    }
}
fn reset_text(window: &Value) -> String {
    let Some(at) = window["resetsAt"].as_i64() else {
        return "Время сброса неизвестно".into();
    };
    let now = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .unwrap_or_default()
        .as_secs() as i64;
    let mins = at.saturating_sub(now).saturating_add(59) / 60;
    if mins <= 0 {
        return "Ожидаем обновления".into();
    }
    let d = mins / 1440;
    let h = mins / 60 % 24;
    let m = mins % 60;
    if d > 0 {
        format!("Сброс через {d} дн. {h} ч")
    } else if h > 0 {
        format!("Сброс через {h} ч {m} мин")
    } else {
        format!("Сброс через {m} мин")
    }
}
fn limits(ui: &mut Ui, t: &mut Session, details: bool) {
    let colors = Palette::ui(ui);
    if t.state != State::Ready {
        return;
    }
    ui.horizontal(|ui| {
        ui.label(
            RichText::new("Осталось · Codex")
                .font(bold(13.))
                .color(colors.fg),
        );
        ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
            if t.loading_limits() {
                ui.add(Spinner::new().size(14.));
            } else if ui
                .add(
                    Button::new(
                        RichText::new(icon_for("\u{e72c}", "↻"))
                            .font(symbol(14.))
                            .color(colors.dim),
                    )
                    .frame(false),
                )
                .on_hover_text("Обновить лимиты")
                .clicked()
            {
                t.refresh_limits();
            }
        });
    });
    let mut any = false;
    for (k, name) in [("primary", "Основной"), ("secondary", "Дополнительный")]
    {
        let w = &t.limits[k];
        let Some(left) = remaining(w) else { continue };
        any = true;
        let tint = if left <= 15. {
            colors.warn
        } else {
            colors.accent
        };
        let (r, _) = ui.allocate_exact_size(
            vec2(ui.available_width(), if details { 52. } else { 46. }),
            Sense::hover(),
        );
        let p = ui.painter();
        let c = r.left_center() + vec2(20., 0.);
        p.circle_stroke(c, 15., Stroke::new(3.5_f32, colors.line));
        if left > 0. {
            let pts = (0..=64)
                .map(|i| {
                    let a = std::f32::consts::TAU * (i as f32 / 64. * left / 100. - 0.25);
                    c + Vec2::angled(a) * 15.
                })
                .collect::<Vec<_>>();
            p.add(Shape::line(
                pts,
                Stroke::new(
                    3.5_f32,
                    if left <= 15. {
                        colors.warn
                    } else if k == "primary" {
                        colors.primary
                    } else {
                        colors.accent
                    },
                ),
            ));
        }
        let fine = Stroke::new(1.4_f32, colors.dim);
        if k == "primary" {
            p.circle_stroke(c, 6.6, fine);
            p.line_segment([c - vec2(0., 4.), c], fine);
            p.line_segment([c, c + vec2(3., 1.5)], fine);
        } else {
            p.rect_stroke(
                Rect::from_center_size(c, vec2(14., 13.)),
                2,
                fine,
                StrokeKind::Inside,
            );
            p.line_segment([c + vec2(-6., -2.), c + vec2(6., -2.)], fine);
            for x in [-3., 3.] {
                p.line_segment([c + vec2(x, -8.), c + vec2(x, -5.)], fine);
            }
        }
        let origin = r.left_center() + vec2(47., -10.);
        p.text(
            origin,
            Align2::LEFT_CENTER,
            duration_label(w, name),
            bold(14.),
            colors.fg,
        );
        p.text(
            r.right_center() - vec2(4., 10.),
            Align2::RIGHT_CENTER,
            percent(left),
            bold(16.),
            tint,
        );
        p.text(
            origin + vec2(0., 20.),
            Align2::LEFT_CENTER,
            reset_text(w),
            font(12.),
            colors.dim,
        );
    }
    if t.limit_error {
        ui.label(label(
            if any {
                "Данные устарели · ошибка обновления"
            } else {
                "Лимиты временно недоступны"
            },
            12.,
            colors.warn,
        ));
    } else if !any {
        ui.label(label(
            if t.loading_limits() {
                "Загрузка…"
            } else {
                "Сервис не передал данные"
            },
            12.,
            colors.dim,
        ));
    }
}

fn mode_switch(ui: &mut Ui, r: Rect, t: &mut Session) {
    let colors = Palette::ui(ui);
    let mut x = r.center().x - 111.;
    for (chat, name, width) in [(true, "Обычный чат", 128.), (false, "Codex", 94.)] {
        let area = Rect::from_min_size(pos2(x, r.top()), vec2(width, r.height()));
        x += width;
        let active = t.p.chat == chat && t.p.assistant.is_none();
        let b = ui
            .interact(area, ui.id().with(("mode", chat)), Sense::click())
            .on_hover_cursor(CursorIcon::PointingHand);
        let p = ui.painter();
        p.text(
            area.center(),
            Align2::CENTER_CENTER,
            name,
            bold(15.),
            if active {
                colors.accent
            } else if b.hovered() {
                colors.fg
            } else {
                colors.dim
            },
        );
        if active {
            p.rect_filled(
                Rect::from_min_max(
                    area.left_bottom() + vec2(12., -3.),
                    area.right_bottom() - vec2(12., 0.),
                ),
                2,
                if ui.visuals().dark_mode {
                    Color32::from_rgb(159, 112, 255)
                } else {
                    colors.primary
                },
            );
        }
        if b.clicked() {
            t.preview.open = false;
            t.dots.open = false;
            #[cfg(windows)]
            {
                t.desktop_dot.open = false;
            }
            t.switch_mode(chat);
        }
        if t.busy {
            b.on_hover_text("Дождитесь ответа или остановите задачу");
        }
    }
}
fn primary(ui: &mut Ui, txt: &str) -> bool {
    let colors = Palette::ui(ui);
    ui.add(
        Button::new(RichText::new(txt).font(bold(15.)).color(Color32::WHITE))
            .min_size(vec2(210., 42.))
            .corner_radius(12)
            .fill(colors.primary),
    )
    .on_hover_cursor(CursorIcon::PointingHand)
    .clicked()
}
fn row(ui: &mut Ui, icon: &str, name: &str, selected: bool) -> Response {
    sized_row(ui, icon, name, selected, ui.available_width())
}
fn sized_row(ui: &mut Ui, icon: &str, name: &str, selected: bool, width: f32) -> Response {
    let colors = Palette::ui(ui);
    let (r, resp) = ui.allocate_exact_size(vec2(width, 34.), Sense::click());
    let p = ui.painter().with_clip_rect(r.shrink(1.));
    if selected || resp.hovered() {
        p.rect_filled(
            r,
            8,
            if selected {
                colors.selected
            } else {
                colors.hover
            },
        );
    }
    let color = if ui.is_enabled() {
        colors.fg
    } else {
        colors.dim
    };
    p.text(
        r.left_center() + vec2(17., 0.),
        Align2::CENTER_CENTER,
        icon,
        symbol(15.),
        color,
    );
    let mut job = text::LayoutJob::simple_singleline(short(name, 100), font(14.), color);
    job.wrap.max_width = (width - 42.).max(1.);
    job.wrap.max_rows = 1;
    job.wrap.break_anywhere = true;
    let text = p.layout_job(job);
    p.galley(
        r.left_center() + vec2(36., -text.size().y / 2.),
        text,
        color,
    );
    resp.on_hover_cursor(CursorIcon::PointingHand)
}
fn tab(ui: &mut Ui, t: &Session, selected: bool, i: usize) -> bool {
    let colors = Palette::ui(ui);
    let (r, resp) = ui.allocate_exact_size(vec2(ui.available_width(), 55.), Sense::click());
    let p = ui.painter().with_clip_rect(r);
    if selected || resp.hovered() {
        p.rect_filled(
            r,
            11,
            if selected {
                colors.selected
            } else {
                colors.card
            },
        );
    }
    let c = r.left_center() + vec2(25., 0.);
    let color = if selected {
        colors.primary
    } else {
        colors.line
    };
    p.circle_filled(c, 15., color);
    let initial =
        t.p.name()
            .chars()
            .next()
            .unwrap_or('?')
            .to_uppercase()
            .to_string();
    p.text(
        c - vec2(0., 1.),
        Align2::CENTER_CENTER,
        initial,
        bold(14.),
        if selected { Color32::WHITE } else { colors.fg },
    );
    let text = p.with_clip_rect(Rect::from_min_max(r.min, r.max - vec2(29., 0.)));
    text.text(
        c + vec2(25., -10.),
        Align2::LEFT_CENTER,
        short(t.p.name(), 21),
        bold(14.),
        colors.fg,
    );
    let (status, col) = if !t.approvals.is_empty() {
        ("Нужно решение".into(), colors.warn)
    } else if t.busy {
        ("В работе".into(), colors.fg)
    } else if t.unread {
        (
            t.live.phase.into(),
            if t.live.failed {
                colors.warn
            } else {
                colors.accent
            },
        )
    } else {
        match t.state {
            State::Waiting => ("Вход в браузере".into(), colors.fg),
            State::Offline | State::Failed => ("Требуется вход".into(), colors.warn),
            State::Connecting => ("Подключение…".into(), colors.dim),
            State::Ready
                if !selected
                    && !t.limit_error
                    && ["primary", "secondary"]
                        .iter()
                        .any(|k| remaining(&t.limits[*k]).is_some()) =>
            {
                let left = ["primary", "secondary"]
                    .iter()
                    .filter_map(|k| {
                        let w = &t.limits[*k];
                        remaining(w).map(|p| {
                            format!(
                                "{} {}",
                                duration_label(w, if *k == "primary" { "I" } else { "II" }),
                                percent(p)
                            )
                        })
                    })
                    .collect::<Vec<_>>()
                    .join("  ·  ");
                (left, colors.dim)
            }
            _ => (
                if t.p.plan.is_empty() {
                    "ChatGPT".to_string()
                } else {
                    format!("ChatGPT {}", t.p.plan.to_uppercase())
                },
                colors.dim,
            ),
        }
    };
    text.text(
        c + vec2(25., 10.),
        Align2::LEFT_CENTER,
        status,
        font(12.),
        col,
    );
    if selected {
        p.text(
            r.right_center() - vec2(16., 0.),
            Align2::CENTER_CENTER,
            icon_for("\u{e73e}", "✓"),
            symbol(14.),
            colors.accent,
        );
    } else if t.busy || t.unread || !t.approvals.is_empty() {
        p.circle_filled(r.right_center() - vec2(16., 0.), 4., col);
    }
    resp.on_hover_text(format!(
        "{}   {}{}",
        t.p.email,
        t.p.plan.to_uppercase(),
        if i < 10 {
            format!("   Ctrl+{}", (i + 1) % 10)
        } else {
            String::new()
        }
    ))
    .on_hover_cursor(CursorIcon::PointingHand)
    .clicked()
}
fn header(ui: &mut Ui, footer: &mut Option<Footer>, t: Option<&mut Session>) -> Option<Response> {
    let colors = Palette::ui(ui);
    let (r, _) = ui.allocate_exact_size(vec2(ui.available_width(), 62.), Sense::hover());
    mark(ui.painter(), r.left_center() + vec2(32., 0.), 15.);
    let word = ui.painter().text(
        r.left_center() + vec2(57., -2.),
        Align2::LEFT_CENTER,
        "Nexora",
        bold(23.),
        colors.fg,
    );
    ui.painter().text(
        word.right_center() + vec2(6., 0.),
        Align2::LEFT_CENTER,
        "Assist",
        bold(23.),
        colors.accent,
    );
    ui.painter().hline(
        r.x_range(),
        r.bottom() - 0.5,
        Stroke::new(1_f32, colors.line),
    );
    let profile = t.map(|t| {
        if t.state == State::Ready {
            mode_switch(ui, r, t);
        }
        let rect = Rect::from_center_size(r.right_center() - vec2(91., 0.), vec2(154., 40.));
        let b = ui
            .interact(rect, ui.id().with("profile-menu"), Sense::click())
            .on_hover_cursor(CursorIcon::PointingHand);
        let p = ui.painter();
        if b.hovered() {
            p.rect_filled(rect, 10, colors.hover);
        }
        let c = rect.left_center() + vec2(19., 0.);
        p.circle_filled(c, 15., colors.selected);
        p.text(
            c,
            Align2::CENTER_CENTER,
            t.p.name()
                .chars()
                .next()
                .unwrap_or('?')
                .to_uppercase()
                .to_string(),
            bold(14.),
            colors.accent,
        );
        let name = Rect::from_min_max(rect.min + vec2(44., 0.), rect.max - vec2(22., 0.));
        p.with_clip_rect(name).text(
            name.left_center(),
            Align2::LEFT_CENTER,
            short(t.p.name(), 10),
            bold(14.),
            colors.fg,
        );
        p.text(
            rect.right_center() - vec2(12., 0.),
            Align2::CENTER_CENTER,
            icon_for("\u{e70d}", "⌄"),
            symbol(11.),
            colors.dim,
        );
        b.on_hover_text(t.p.name())
    });
    let area = Rect::from_center_size(
        r.right_center() - vec2(if profile.is_some() { 197. } else { 36. }, 0.),
        Vec2::splat(34.),
    );
    let button = ui
        .interact(
            area,
            ui.make_persistent_id("settings-trigger"),
            Sense::click(),
        )
        .on_hover_cursor(CursorIcon::PointingHand);
    if button.clicked() {
        *footer = Some(Footer::Settings);
        ui.ctx().request_repaint();
    }
    let active = button.hovered() || button.has_focus() || *footer == Some(Footer::Settings);
    if active {
        ui.painter().rect_filled(area, 9, colors.selected);
    }
    ui.painter().text(
        area.center(),
        Align2::CENTER_CENTER,
        icon_for("\u{e713}", "⚙"),
        symbol(18.),
        if active { colors.accent } else { colors.dim },
    );
    button.widget_info(|| WidgetInfo::labeled(WidgetType::Button, true, "Настройки"));
    button.on_hover_text("Настройки · тема и шрифт");
    profile
}
fn menu_item(ui: &mut Ui, selected: bool, glyph: &str, name: &str, lines: &[&str]) -> bool {
    let colors = Palette::ui(ui);
    let height = 36. + 17. * lines.len() as f32;
    let (rect, response) =
        ui.allocate_exact_size(vec2(ui.available_width(), height), Sense::click());
    let p = ui.painter();
    if response.hovered() || response.has_focus() || selected {
        p.rect_filled(
            rect,
            9,
            if selected {
                colors.selected
            } else {
                colors.hover
            },
        );
    }
    let pos = rect.left_top() + vec2(20., 18.);
    p.text(
        pos,
        Align2::CENTER_CENTER,
        glyph,
        symbol(15.),
        if selected { colors.accent } else { colors.fg },
    );
    p.text(
        pos + vec2(18., -1.),
        Align2::LEFT_CENTER,
        name,
        bold(14.),
        colors.fg,
    );
    if selected {
        p.text(
            rect.right_top() + vec2(-18., 18.),
            Align2::CENTER_CENTER,
            icon_for("\u{e73e}", "✓"),
            symbol(14.),
            colors.accent,
        );
    }
    for (n, line) in lines.iter().enumerate() {
        p.text(
            pos + vec2(18., 18. + n as f32 * 17.),
            Align2::LEFT_CENTER,
            *line,
            font(13.),
            colors.dim,
        );
    }
    response.widget_info(|| WidgetInfo::labeled(WidgetType::Button, true, name));
    response.on_hover_cursor(CursorIcon::PointingHand).clicked()
}

fn access_menu(ui: &mut Ui, t: &mut Session) {
    let colors = Palette::ui(ui);
    let id = Id::new(("access", t.p.id));
    let caption = if t.full_access {
        "Полный доступ"
    } else {
        "В папке проекта"
    };
    let compact = ui.available_width() < 600.;
    let (rect, response) = ui.allocate_exact_size(
        vec2(if compact || t.full_access { 168. } else { 228. }, 34.),
        Sense::click(),
    );
    let response = response
        .on_hover_cursor(CursorIcon::PointingHand)
        .on_hover_text(if t.full_access{"Без подтверждений Codex. Агент может изменять и удалять файлы вне проекта и обращаться к сети."}else{"Настроить доступ к файлам и командам"})
        .on_disabled_hover_text("Чтобы изменить доступ, завершите или остановите задачу");
    let p = ui.painter();
    if response.clicked() {
        ui.memory_mut(|m| m.toggle_popup(id));
    }
    let open = ui.memory(|m| m.is_popup_open(id));
    let ink = if t.full_access {
        colors.accent
    } else {
        colors.fg
    };
    if t.full_access || open || response.hovered() || response.has_focus() {
        p.rect_filled(
            rect,
            9,
            if t.full_access {
                colors.selected
            } else {
                colors.hover
            },
        );
    }
    p.text(
        rect.left_center() + vec2(15., 0.),
        Align2::CENTER_CENTER,
        if t.full_access {
            icon_for("\u{e785}", "!")
        } else {
            icon_for("\u{ea18}", "◇")
        },
        symbol(15.),
        ink,
    );
    p.text(
        rect.left_center() + vec2(30., -1.),
        Align2::LEFT_CENTER,
        if compact || t.full_access {
            caption.to_owned()
        } else {
            format!("Доступ · {caption}")
        },
        font(14.),
        ink,
    );
    p.text(
        rect.right_center() - vec2(13., 0.),
        Align2::CENTER_CENTER,
        if open {
            icon_for("\u{e70e}", "⌃")
        } else {
            icon_for("\u{e70d}", "⌄")
        },
        symbol(11.),
        colors.dim,
    );
    response.widget_info(|| {
        WidgetInfo::labeled(WidgetType::Button, true, format!("Доступ · {caption}"))
    });
    if !ui.is_enabled() {
        if open {
            ui.memory_mut(|m| m.close_popup());
        }
        return;
    }
    popup::popup_above_or_below_widget(
        ui,
        id,
        &response,
        AboveOrBelow::Above,
        popup::PopupCloseBehavior::CloseOnClickOutside,
        |ui| {
            ui.set_width(348.);
            ui.spacing_mut().item_spacing.y = 3.;
            for (access, icon, name, explanation) in [
                (
                    false,
                    icon_for("\u{ea18}", "◇"),
                    "В папке проекта",
                    [
                        "Правки в выбранной папке. Для действий",
                        "за её пределами нужны разрешения.",
                    ],
                ),
                (
                    true,
                    icon_for("\u{e785}", "!"),
                    "Полный доступ",
                    [
                        "Файлы и сеть без подтверждений Codex.",
                        "Возможны правки и удаление вне проекта.",
                    ],
                ),
            ] {
                if menu_item(ui, t.full_access == access, icon, name, &explanation) {
                    t.set_access(access);
                    ui.memory_mut(|m| m.close_popup());
                }
            }
        },
    );
}
fn splash(ui: &mut Ui, state: State, error: &str, known: &str, cancel: bool) -> (bool, bool) {
    let colors = Palette::ui(ui);
    let mut login = false;
    let mut back = false;
    ui.vertical_centered(|ui| {
        ui.add_space((ui.available_height() * 0.43 - 135.).max(5.));
        let (r, _) = ui.allocate_exact_size(vec2(280., 112.), Sense::hover());
        let c = r.center();
        let p = ui.painter();
        mark(p, c, 40.);
        let waiting = matches!(state, State::Connecting | State::Waiting | State::Leaving);
        ui.label(title(
            match state {
                State::Connecting => "Подключение к Codex",
                State::Waiting => "Завершите вход в браузере",
                State::Leaving => "Отключение аккаунта",
                State::Failed => "Нет подключения",
                State::Offline => "Войдите в ChatGPT",
                _ => "Ваши аккаунты в одном окне",
            },
            28.,
        ));
        ui.add_space(3.);
        let sub = match state {
            State::Waiting => "Выберите нужный аккаунт ChatGPT и вернитесь сюда.",
            State::Offline if !known.is_empty() => known,
            State::Connecting | State::Leaving | State::Failed => "",
            _ => "Переключайтесь между профилями, пока Codex работает в фоне.",
        };
        if !sub.is_empty() {
            ui.label(label(sub, 15., colors.dim));
        }
        if !error.is_empty() {
            ui.label(label(error, 14., colors.warn));
        }
        ui.add_space(17.);
        if waiting {
            ui.spinner();
        } else {
            login = primary(
                ui,
                if state == State::Failed {
                    "Повторить"
                } else {
                    "Войти через ChatGPT"
                },
            );
            ui.add_space(4.);
            ui.label(label(
                "Вход на сайте OpenAI в вашем браузере",
                12.,
                colors.dim,
            ));
        }
        if cancel {
            back = ui
                .add(
                    Button::new(if waiting {
                        "Отменить вход"
                    } else {
                        "Убрать профиль"
                    })
                    .frame(false),
                )
                .clicked();
        }
    });
    (login, back)
}
impl Desk {
    fn shared_dialog(&mut self, ctx: &Context) {
        let Some(i) = self
            .tabs
            .iter()
            .position(|t| Some(t.p.id) == self.reading && t.state == State::Ready)
        else {
            self.end_reading();
            return;
        };
        let target = &self.tabs[self.active];
        let ready = target.state == State::Ready
            && !target.busy
            && target.draft.is_empty()
            && target.photos.empty()
            && target.skills.selected.is_none();
        let source = &self.tabs[i];
        let shared = &source.shared;
        let mut close = false;
        let mut earlier = false;
        let mut copy = false;
        let modal=Modal::new(Id::new(("read-history",source.p.id))).show(ctx,|ui|{
            let colors=Palette::ui(ui);
            ui.set_width((ctx.screen_rect().width()-110.).min(690.));
            ui.label(title(format!("История · {}",short(source.p.name(),35)),20.));
            ui.label(label(format!("Активный аккаунт · {}",short(target.p.name(),45)),14.,colors.accent));
            if shared.error{ui.colored_label(colors.warn,"Не удалось прочитать переписку.");}
            if shared.loading(){ui.spinner();}else if shared.next.is_some() || shared.error{earlier=ui.button("Загрузить предыдущие сообщения").clicked();}
            ui.separator();
            ScrollArea::vertical().id_salt(&shared.id).max_height((ctx.screen_rect().height()-300.).max(96.)).stick_to_bottom(true).show(ui,|ui|{
                for (i,(assistant,text)) in shared.messages.iter().enumerate() {
                    ui.push_id(i,|ui|{
                        ui.label(label(if *assistant{"Помощник"}else{"Пользователь"},13.,colors.dim));
                        if *assistant {markdown::show(ui,text,false)} else {markdown::plain(ui,text);}
                        ui.add_space(6.);
                    });
                }
            });
            ui.separator();
            ui.label(label("В новый чат попадёт только загруженный текст. Проверьте его перед отправкой с текущего аккаунта.",13.,colors.dim));
            ui.horizontal(|ui|{
                copy=ui.add_enabled(ready && !shared.loading() && !shared.text.is_empty(),Button::new(label("Продолжить в новом черновике",14.,Color32::WHITE)).fill(colors.primary)).on_disabled_hover_text("Дождитесь загрузки и освободите черновик активного аккаунта").clicked();
                close=ui.button("Закрыть").clicked();
            });
        });
        if close || modal.should_close() {
            self.end_reading();
        } else if earlier {
            self.tabs[i].more_shared();
        } else if copy {
            self.copy_context();
        }
    }
    fn history_panel(&mut self, ui: &mut Ui, ctx: &Context) {
        let colors = Palette::ui(ui);
        let mode = self.tabs[self.active].p.chat;
        let assistant = self.tabs[self.active].p.assistant;
        let mut pick = None;
        let mut more = None;
        let mut boot = None;
        let mut action = None;
        ScrollArea::vertical()
            .id_salt((
                "history",
                mode,
                self.all_history,
                if self.all_history { 0 } else { self.active },
            ))
            .min_scrolled_height(0.)
            .show(ui, |ui| {
                ui.add_space(6.);
                ui.horizontal(|ui| {
                    let t = &mut self.tabs[self.active];
                    crate::selection::edit(
                        ui,
                        TextEdit::singleline(&mut t.search)
                            .hint_text(label("Поиск по чатам", 14., colors.dim))
                            .desired_width((ui.available_width() - 94.).max(60.))
                            .margin(vec2(10., 7.)),
                    );
                    if ui
                        .add_enabled(
                            t.state == State::Ready,
                            Button::new(label("Архив", 13., colors.accent))
                                .min_size(vec2(60., 32.)),
                        )
                        .on_hover_cursor(CursorIcon::PointingHand)
                        .on_hover_text("Архив текущего профиля")
                        .clicked()
                    {
                        t.load_archive(false);
                        self.footer = Some(Footer::Archive);
                    }
                });
                ui.horizontal(|ui| {
                    ui.label(label(
                        if mode {
                            "Беседы"
                        } else {
                            "Задачи Codex"
                        },
                        13.,
                        colors.dim,
                    ));
                    if self.tabs.len() > 1 {
                        ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                            let b = ui
                                .selectable_label(
                                    self.all_history,
                                    label("Все аккаунты", 13., colors.accent),
                                )
                                .on_hover_text(
                                    "Читать переписку других профилей без переключения аккаунта.",
                                );
                            if b.clicked() {
                                self.all_history = !self.all_history;
                            }
                        });
                    }
                });
                let query = self.tabs[self.active].search.to_lowercase();
                for (index, t) in self.tabs.iter().enumerate() {
                    if index != self.active && !self.all_history {
                        continue;
                    }
                    ui.push_id(t.p.id, |ui| {
                        if self.all_history {
                            ui.label(label(
                                short(t.p.name(), 26),
                                13.,
                                if index == self.active {
                                    colors.accent
                                } else {
                                    colors.dim
                                },
                            ))
                            .on_hover_text(&t.p.email);
                        }
                        if self.all_history && t.state == State::Dormant {
                            if ui.small_button("Загрузить чаты").clicked() {
                                boot = Some(index);
                            }
                            return;
                        }
                        if t.state != State::Ready {
                            if self.all_history {
                                ui.label(label(
                                    if t.state == State::Connecting {
                                        "Подключение…"
                                    } else {
                                        "Требуется вход"
                                    },
                                    12.,
                                    colors.dim,
                                ));
                            }
                            return;
                        }
                        let mut found = false;
                        for thread in &t.threads {
                            if !t.matches_mode(thread, mode, assistant) {
                                continue;
                            }
                            let name = thread_name(thread);
                            if !query.is_empty() && !name.to_lowercase().contains(&query) {
                                continue;
                            }
                            found = true;
                            let opened = thread["id"] == t.thread && mode == t.p.chat;
                            let mine = index == self.active;
                            ui.push_id(s(&thread["id"]), |ui| {
                                ui.horizontal(|ui| {
                                    let width = (ui.available_width()
                                        - if mine { 40. } else { 0. })
                                    .max(40.);
                                    ui.add_enabled_ui(!mine || !t.busy || opened, |ui| {
                                        if sized_row(
                                            ui,
                                            icon_for("\u{e8bd}", "□"),
                                            name,
                                            opened && mine,
                                            width,
                                        )
                                        .on_hover_text(short(name, 150))
                                        .clicked()
                                        {
                                            pick = Some((index, s(&thread["id"])));
                                        }
                                    });
                                    if mine {
                                        ui.add_enabled_ui(t.can_manage_threads(), |ui| {
                                            if let Some(choice) = thread_menu(ui, false) {
                                                action = Some((
                                                    choice,
                                                    s(&thread["id"]),
                                                    short(name, 100),
                                                ));
                                            }
                                        });
                                    }
                                });
                            });
                        }
                        if !found && !t.listing() {
                            ui.label(label(
                                if query.is_empty() {
                                    "Здесь появится история чатов"
                                } else {
                                    "Нет совпадений"
                                },
                                13.,
                                colors.dim,
                            ));
                        }
                        if t.listing() {
                            ui.spinner();
                        } else if t.more_threads.is_some()
                            && ui.small_button("Загрузить ещё").clicked()
                        {
                            more = Some(index);
                        }
                    });
                }
            });
        if let Some(i) = boot {
            self.tabs[i].boot(&self.root, ctx, false);
        }
        if let Some(i) = more {
            self.tabs[i].older_threads();
        }
        if let Some((i, id)) = pick {
            self.visit(i, mode, id, ctx);
        }
        if let Some((choice, id, name)) = action {
            self.thread_action(choice, id, name, false);
        }
    }
    pub fn render(&mut self, ctx: &Context) {
        crate::selection::begin(ctx);
        let colors = Palette::of(ctx.theme() == Theme::Dark);
        self.status_bar(ctx, colors);
        if !self.warning.is_empty() {
            TopBottomPanel::top("error").show(ctx, |ui| {
                ui.colored_label(colors.warn, &self.warning);
            });
        }
        TopBottomPanel::top("navbar")
            .show_separator_line(false)
            .frame(Frame::new().fill(colors.bg))
            .show(ctx, |ui| {
                if let Some(b) = header(ui, &mut self.footer, self.tabs.get_mut(self.active)) {
                    let id = Id::new("accounts-pop");
                    if b.clicked() {
                        ui.memory_mut(|m| m.toggle_popup(id));
                    }
                    popup::popup_below_widget(
                        ui,
                        id,
                        &b,
                        popup::PopupCloseBehavior::CloseOnClickOutside,
                        |ui| {
                            ui.set_width(244.);
                            let mut selected = None;
                            ScrollArea::vertical().max_height(240.).show(ui, |ui| {
                                for (i, t) in self.tabs.iter().enumerate() {
                                    if tab(ui, t, i == self.active, i) {
                                        selected = Some(i);
                                    }
                                }
                            });
                            if let Some(i) = selected {
                                self.select(i, ctx);
                                ui.memory_mut(|m| m.close_popup());
                            }
                            if row(ui, icon_for("\u{e713}", "⚙"), "Управление профилем", false)
                                .clicked()
                            {
                                self.manage = true;
                                ui.memory_mut(|m| m.close_popup());
                            }
                            if row(ui, icon_for("\u{e710}", "+"), "Добавить аккаунт", false)
                                .clicked()
                            {
                                self.add(ctx);
                                ui.memory_mut(|m| m.close_popup());
                            }
                        },
                    );
                }
            });
        if self.tabs.is_empty() {
            CentralPanel::default()
                .frame(Frame::new().fill(colors.bg).inner_margin(20))
                .show(ctx, |ui| {
                    if splash(ui, State::Dormant, "", "", false).0 {
                        self.add(ctx);
                    }
                    ui.painter().text(
                        ui.max_rect().center_bottom() - vec2(0., 10.),
                        Align2::CENTER_BOTTOM,
                        concat!(
                            "Nexora Assist  ",
                            env!("CARGO_PKG_VERSION"),
                            "     ·     Чат и Codex"
                        ),
                        font(12.),
                        colors.dim,
                    );
                });
            return;
        }
        SidePanel::left("sidebar")
            .exact_width(270.)
            .resizable(false)
            .frame(Frame::new().fill(colors.side).inner_margin(12))
            .show(ctx, |ui| {
                let mut selected = None;
                TopBottomPanel::bottom("accounts")
                    .frame(Frame::new())
                    .show_inside(ui, |ui| {
                        ui.add_space(4.);
                        limits(ui, &mut self.tabs[self.active], false);
                        ui.separator();
                        ui.horizontal(|ui| {
                            ui.add_space(5.);
                            ui.label(label("Аккаунты", 13., colors.dim));
                            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                                if ui
                                    .add(
                                        Button::new(label("Управление", 12., colors.accent))
                                            .frame(false),
                                    )
                                    .clicked()
                                {
                                    self.manage = true;
                                }
                            });
                        });
                        ScrollArea::vertical()
                            .id_salt("profiles")
                            .min_scrolled_height(52.)
                            .max_height(
                                (ctx.screen_rect().height() * 0.32)
                                    .min(240.)
                                    .min((ctx.screen_rect().height() - 496.).max(60.)),
                            )
                            .show(ui, |ui| {
                                for (i, t) in self.tabs.iter().enumerate() {
                                    if tab(ui, t, i == self.active, i) {
                                        selected = Some(i);
                                    }
                                }
                            });
                        if row(ui, icon_for("\u{e710}", "+"), "Добавить аккаунт", false).clicked()
                        {
                            self.add(ctx);
                        }
                    });
                if let Some(i) = selected {
                    self.select(i, ctx);
                }
                let t = &mut self.tabs[self.active];
                ui.push_id(t.p.id, |ui| {
                    let enabled = t.state == State::Ready && !t.busy;
                    ui.add_enabled_ui(enabled, |ui| {
                        if row(ui, icon_for("\u{e70f}", "✎"), "Новый чат", false).clicked()
                            || (enabled
                                && ctx.input_mut(|i| i.consume_key(Modifiers::CTRL, Key::N)))
                        {
                            t.choose(String::new());
                        }
                        if !t.p.chat {
                            folder_button(ui, t, true);
                        }
                    });
                    let mut modes = |ui: &mut Ui, menu: bool| {
                        ui.add_enabled_ui(enabled, |ui| {
                            if row(
                                ui,
                                icon_for("\u{e77b}", "●"),
                                "Помощник",
                                t.p.assistant == Some(session::PERSONAL),
                            )
                            .on_hover_text("Личная беседа · лимиты Codex")
                            .clicked()
                            {
                                t.assistant_mode(session::PERSONAL);
                                if menu {
                                    ui.close_menu();
                                }
                            }
                            let custom = t.p.assistant.filter(|id| *id != session::PERSONAL);
                            if row(ui, icon_for("\u{e716}", "⋯"), "Мои Dots", custom.is_some())
                                .on_hover_text("Собственные агенты · лимиты Codex")
                                .clicked()
                            {
                                if let Some(id) = custom.or_else(|| t.p.dots.first().map(|d| d.id))
                                {
                                    t.assistant_mode(id);
                                } else {
                                    t.add_dot();
                                }
                                if menu {
                                    ui.close_menu();
                                }
                            }
                        });
                        ui.add_enabled_ui(t.state == State::Ready, |ui| {
                            #[cfg(windows)]
                            if row(
                                ui,
                                icon_for("\u{e8bd}", "●"),
                                "OpenAI Dot",
                                t.desktop_dot.open,
                            )
                            .on_hover_text("Сообщения из открытого Dot в ChatGPT для Windows")
                            .clicked()
                            {
                                t.dots.open = false;
                                t.desktop_dot.show();
                                if menu {
                                    ui.close_menu();
                                }
                            }
                            #[cfg(not(windows))]
                            if row(
                                ui,
                                icon_for("\u{e712}", "⋯"),
                                "OpenAI Dot · веб",
                                t.dots.open,
                            )
                            .on_hover_text("Открыть Dots с отдельным входом в ChatGPT")
                            .clicked()
                            {
                                t.dots.show_dots();
                                if menu {
                                    ui.close_menu();
                                }
                            }
                        });
                    };
                    if ctx.screen_rect().height() < 660. {
                        ui.menu_button("Помощник и Dots", |ui| {
                            ui.set_width(215.);
                            modes(ui, true);
                        });
                    } else {
                        modes(ui, false);
                    }
                });
                self.history_panel(ui, ctx);
            });
        let t = &mut self.tabs[self.active];
        CentralPanel::default()
            .frame(Frame::new().fill(colors.bg).inner_margin(17))
            .show(ctx, |ui| {
                ui.push_id(t.p.id, |ui| {
                    ui.set_min_size(ui.available_size());
                    if t.state != State::Ready {
                        let (go, cancel) = splash(
                            ui,
                            t.state,
                            &t.error,
                            &t.p.email,
                            (t.state == State::Waiting && !t.login_id.is_empty())
                                || (t.p.owner.is_empty()
                                    && t.p.email.is_empty()
                                    && matches!(t.state, State::Failed | State::Offline)),
                        );
                        if go {
                            if t.state == State::Failed {
                                t.boot(&self.root, ctx, true)
                            } else {
                                t.login()
                            }
                        }
                        if cancel {
                            if t.state == State::Waiting {
                                t.cancel();
                            }
                            if t.p.owner.is_empty() && t.p.email.is_empty() {
                                t.state = State::Removed;
                            }
                            ctx.request_repaint();
                        }
                    } else {
                        chat(ui, t);
                    }
                });
            });
        if t.skills.open && !t.p.chat && t.state == State::Ready {
            skills_dialog(ctx, t);
        }
        if self.reading.is_some() {
            self.shared_dialog(ctx);
        }
        if self.manage {
            let t = &mut self.tabs[self.active];
            let modal=Modal::new(Id::new("manage")).frame(Frame::new().fill(colors.card).inner_margin(24).corner_radius(18)).show(ctx,|ui|{
                ui.set_width(380.);
                ui.label(title("Управление профилем",21.));
                ui.label(label(format!("{}  {}",t.p.email,t.p.workspace),14.,colors.dim));
                ui.add_space(10.);
                profile_name(ui, &mut t.p.label);
                ui.add_space(12.);
                limits(ui,t,true);
                ui.add_space(10.);ui.separator();
                if self.confirm{
                    ui.label("Выйти из ChatGPT и убрать профиль из списка? Локальные файлы и история останутся на компьютере.");
                    if ui.button(label("Выйти и убрать",14.,colors.warn)).clicked(){t.logout();self.manage=false;}
                }
                ui.horizontal(|ui|{
                    if !self.confirm && ui.add_enabled(!t.busy&&matches!(t.state,State::Ready|State::Offline),Button::new(label("Отключить аккаунт",14.,colors.warn))).clicked(){self.confirm=true;}
                    ui.with_layout(Layout::right_to_left(Align::Center),|ui|{
                        if ui.button("Готово").clicked(){self.manage=false;}
                    });
                });
            });
            if modal.should_close() {
                self.manage = false;
            }
            if !self.manage {
                self.confirm = false;
            }
        }
        if self.close {
            Modal::new(Id::new("close")).show(ctx, |ui| {
                ui.set_width(370.);
                ui.label(title("Завершить работу?", 20.));
                ui.label("Закрытие окна прервёт задачи во всех профилях.");
                ui.horizontal(|ui| {
                    if ui.button("Оставить открытым").clicked() {
                        self.close = false;
                    }
                    if ui.button("Закрыть").clicked() {
                        self.allow_close = true;
                        ctx.send_viewport_cmd(ViewportCommand::Close);
                    }
                });
            });
        }
    }
}
fn folder_button(ui: &mut Ui, t: &mut Session, sidebar: bool) {
    let colors = Palette::ui(ui);
    let name = if sidebar || t.p.project.is_none() {
        "Выбрать папку проекта".to_string()
    } else {
        let path = t.project_path();
        format!(
            "Папка · {}",
            path.file_name()
                .unwrap_or(path.as_os_str())
                .to_string_lossy()
        )
    };
    let width = if sidebar {
        ui.available_width()
    } else if t.p.project.is_none() {
        227.
    } else {
        (ui.available_width() - 224.).min(334.)
    };
    let (r, b) = ui.allocate_exact_size(vec2(width, 34.), Sense::click());
    let p = ui.painter();
    if !sidebar || b.hovered() {
        p.rect_filled(
            r,
            9,
            if b.hovered() {
                colors.hover
            } else {
                colors.selected
            },
        );
    }
    let ink = if sidebar { colors.fg } else { colors.accent };
    let c = r.left_center() + vec2(18., 0.);
    let outline = [
        (-8., -6.),
        (-2., -6.),
        (0., -3.5),
        (7., -3.5),
        (8., -2.5),
        (8., 5.5),
        (7., 6.5),
        (-7., 6.5),
        (-8., 5.5),
        (-8., -6.),
    ];
    p.add(Shape::line(
        outline.into_iter().map(|(x, y)| c + vec2(x, y)).collect(),
        Stroke::new(1.4_f32, ink),
    ));
    p.line_segment(
        [c + vec2(-8., -1.), c + vec2(8., -1.)],
        Stroke::new(1.2_f32, ink),
    );
    let rect = Rect::from_min_max(
        r.min + vec2(36., 0.),
        r.max - vec2(if sidebar { 4. } else { 26. }, 0.),
    );
    let galley = p.layout(
        name.clone(),
        if sidebar { font(14.) } else { bold(14.) },
        ink,
        f32::INFINITY,
    );
    p.with_clip_rect(rect).galley(
        rect.left_center() - vec2(0., galley.size().y * 0.5 + 1.),
        galley,
        ink,
    );
    if !sidebar {
        p.text(
            r.right_center() - vec2(15., 0.),
            Align2::CENTER_CENTER,
            icon_for("\u{e70d}", "⌄"),
            symbol(11.),
            ink,
        );
    }
    b.widget_info(|| WidgetInfo::labeled(WidgetType::Button, ui.is_enabled(), name.as_str()));
    if b.on_hover_cursor(CursorIcon::PointingHand)
        .on_hover_text(format!(
            "{}\nСмена папки откроет новый чат и сохранит черновик.",
            t.project_path().display()
        ))
        .on_disabled_hover_text("Смена папки доступна после завершения задачи")
        .clicked()
    {
        pick(t);
    }
}
fn pick(t: &mut Session) {
    if let Some(dir) = rfd::FileDialog::new()
        .set_title("Выберите папку проекта")
        .pick_folder()
    {
        t.set_project(dir);
    }
}
fn profile_name(ui: &mut Ui, name: &mut String) {
    let colors = Palette::ui(ui);
    ui.vertical(|ui| {
        ui.spacing_mut().item_spacing.y = 7.;
        let caption = ui.label(title("Название профиля", 14.));
        let visuals = ui.visuals_mut();
        visuals.widgets.inactive.bg_stroke = Stroke::new(1_f32, colors.line);
        visuals.widgets.hovered.bg_stroke = Stroke::new(1_f32, colors.dim);
        visuals.selection.stroke = Stroke::new(1.5_f32, colors.accent);
        crate::selection::edit(
            ui,
            TextEdit::singleline(name)
                .char_limit(36)
                .font(font(15.))
                .hint_text(label("Например, Работа", 15., colors.dim))
                .margin(Margin::symmetric(12, 10))
                .desired_width(f32::INFINITY),
        )
        .labelled_by(caption.id);
    });
}
fn level_name(level: &str) -> &str {
    match level {
        "low" => "Быстрый",
        "medium" => "Средний",
        "high" => "Высокий",
        "xhigh" => "Очень высокий",
        "minimal" => "Минимальный",
        "none" => "Отключено",
        "" => "Уровень",
        other => other,
    }
}
fn picker(ui: &mut Ui, name: &str, width: f32, fill: Color32, ink: Color32) -> Response {
    let (r, b) = ui.allocate_exact_size(vec2(width, 34.), Sense::click());
    let p = ui.painter();
    p.rect_filled(r, 9, fill);
    if b.hovered() || b.has_focus() {
        p.rect_stroke(
            r,
            9,
            Stroke::new(1_f32, ink.gamma_multiply(0.55)),
            StrokeKind::Inside,
        );
    }
    let area = Rect::from_min_max(r.min + vec2(10., 0.), r.max - vec2(28., 0.));
    let galley = p.layout(name.to_string(), font(14.), ink, f32::INFINITY);
    let shown = if galley.size().x > area.width() {
        let mut job = text::LayoutJob::simple_singleline(name.to_owned(), font(14.), ink);
        job.wrap.max_width = area.width();
        job.wrap.max_rows = 1;
        job.wrap.break_anywhere = true;
        p.layout_job(job)
    } else {
        galley
    };
    p.with_clip_rect(area).galley(
        area.left_center() - vec2(0., shown.size().y / 2. + 0.5),
        shown,
        ink,
    );
    p.text(
        r.right_center() - vec2(14., 0.),
        Align2::CENTER_CENTER,
        icon_for("\u{e70d}", "⌄"),
        symbol(11.),
        ink,
    );
    b.widget_info(|| WidgetInfo::labeled(WidgetType::Button, ui.is_enabled(), name));
    b.on_hover_cursor(CursorIcon::PointingHand)
}
fn effort_slider<'a>(ui: &mut Ui, id: Id, levels: &[&'a str], current: &str) -> Option<&'a str> {
    let colors = Palette::ui(ui);
    if levels.len() < 2 {
        if let Some(level) = levels.first() {
            ui.label(label(level_name(level), 14., colors.accent));
        }
        return None;
    }
    let (rect, response) =
        ui.allocate_exact_size(vec2(ui.available_width(), 60.), Sense::click_and_drag());
    let response = response.on_hover_cursor(CursorIcon::PointingHand);
    let last = levels.len() - 1;
    let padding = if last == 3 { 46. } else { 54. };
    let left = rect.left() + padding;
    let right = rect.right() - padding;
    let at = |x: f32| pos2(lerp(left..=right, x), rect.top() + 20.);
    let mut index = levels.iter().position(|&l| l == current);
    let mut drag = None;
    if let Some(pos) = response
        .interact_pointer_pos()
        .filter(|_| response.clicked() || response.dragged() || response.drag_stopped())
    {
        let fraction = remap_clamp(pos.x, left..=right, 0.0..=1.0);
        index = Some((fraction * last as f32).round() as usize);
        if response.dragged() {
            drag = Some(fraction);
        }
        response.request_focus();
    }
    if response.has_focus() {
        let step = ui.input_mut(|i| {
            if i.consume_key(Modifiers::NONE, Key::ArrowRight) {
                1
            } else if i.consume_key(Modifiers::NONE, Key::ArrowLeft) {
                -1
            } else {
                0
            }
        });
        if step != 0 {
            index = Some(index.unwrap_or(0).saturating_add_signed(step).min(last));
        }
    }
    let fraction = drag.unwrap_or(index.unwrap_or(0) as f32 / last as f32);
    let animated = ui.ctx().animate_value_with_time(
        id.with("position"),
        fraction,
        if drag.is_some() { 0. } else { 0.16 },
    );
    let x = drag.unwrap_or(animated);
    let hot = ui.ctx().animate_bool_with_time(
        id.with("hover"),
        response.hovered() || response.dragged() || response.has_focus(),
        0.12,
    );
    let p = ui.painter();
    p.line_segment([at(0.), at(1.)], Stroke::new(5_f32, colors.line));
    if index.is_some() {
        p.line_segment([at(0.), at(x)], Stroke::new(5_f32, colors.primary));
    }
    for (i, level) in levels.iter().enumerate() {
        let f = i as f32 / last as f32;
        let point = at(f);
        p.circle_filled(
            point,
            4.,
            if f <= x && index.is_some() {
                colors.primary
            } else {
                colors.dim
            },
        );
        p.text(
            point + vec2(0., 24.),
            Align2::CENTER_CENTER,
            level_name(level),
            font(12.),
            if Some(i) == index {
                colors.accent
            } else {
                colors.dim
            },
        );
    }
    let selected = *levels.get(index?)?;
    p.circle_filled(at(x), 12. + hot * 3., colors.accent.gamma_multiply(0.16));
    p.circle_filled(at(x), 8. + hot, colors.primary);
    p.circle_filled(at(x), 4. + hot, Color32::WHITE);
    (selected != current).then_some(selected)
}

fn effort_menu(ui: &mut Ui, t: &mut Session) {
    let colors = Palette::ui(ui);
    let id = Id::new(("effort", t.p.id, t.p.chat));
    let current = t.effort().unwrap_or("").to_string();
    let width = if current == "xhigh" { 146. } else { 113. };
    let button = picker(
        ui,
        level_name(&current),
        width,
        colors.selected,
        colors.accent,
    )
    .on_hover_text("Уровень рассуждения модели");
    if button.clicked() {
        ui.memory_mut(|m| m.toggle_popup(id));
    }
    if !ui.is_enabled() {
        return;
    }
    popup::popup_above_or_below_widget(
        ui,
        id,
        &button,
        AboveOrBelow::Above,
        popup::PopupCloseBehavior::CloseOnClickOutside,
        |ui| {
            let levels: Vec<_> = session::EFFORTS
                .into_iter()
                .filter(|level| {
                    t.current_model()
                        .is_some_and(|m| m.levels.iter().any(|e| e == level))
                })
                .collect();
            ui.set_width(if levels.len() == 4 { 352. } else { 278. });
            ui.label(label("  Уровень рассуждения", 13., colors.dim));
            if let Some(level) = effort_slider(ui, id, &levels, &current) {
                t.set_effort(level);
            }
            if levels.is_empty() {
                ui.label(label(
                    if t.selected_model().is_none() {
                        "Выберите модель вместо «Авто»"
                    } else {
                        "Модель не сообщила доступные уровни"
                    },
                    12.,
                    colors.dim,
                ));
            }
        },
    );
}
fn model_and_send(ui: &mut Ui, t: &mut Session, submit: &mut bool) {
    let colors = Palette::ui(ui);
    ui.allocate_ui_with_layout(
        vec2(ui.available_width(), 34.),
        Layout::right_to_left(Align::Center),
        |ui| {
            let stop = t.busy && !t.turn.is_empty();
            if stop {
                let (r, response) = ui.allocate_exact_size(Vec2::splat(34.), Sense::click());
                response.widget_info(|| {
                    WidgetInfo::labeled(WidgetType::Button, true, "Остановить ответ")
                });
                let hover = response.hovered() || response.has_focus();
                let radius = if response.is_pointer_button_down_on() {
                    15.
                } else {
                    17.
                };
                ui.painter().circle_filled(
                    r.center(),
                    radius,
                    if hover { colors.primary } else { colors.fg },
                );
                ui.painter().rect_filled(
                    Rect::from_center_size(r.center(), Vec2::splat(13.)),
                    3,
                    if hover { Color32::WHITE } else { colors.bg },
                );
                if response
                    .on_hover_cursor(CursorIcon::PointingHand)
                    .on_hover_text("Остановить ответ")
                    .clicked()
                {
                    t.interrupt();
                }
            }
            if ui
                .add_enabled(
                    t.can_submit(),
                    Button::new(
                        RichText::new(icon_for("\u{e74a}", "↑"))
                            .font(symbol(16.))
                            .color(Color32::WHITE),
                    )
                    .corner_radius(18)
                    .min_size(Vec2::splat(34.))
                    .fill(colors.primary),
                )
                .on_hover_cursor(CursorIcon::PointingHand)
                .on_hover_text(if t.task_running() {
                    "Дополнить текущую задачу · Enter"
                } else {
                    "Отправить · Enter"
                })
                .clicked()
            {
                *submit = true;
            }
            if t.task_running() {
                ui.label(label("Дополнить задачу", 13., colors.dim));
                return;
            }
            if t.busy {
                ui.disable();
            }
            effort_menu(ui, t);
            let current = t.selected_model().unwrap_or("Авто").to_owned();
            let natural = ui
                .painter()
                .layout(current.clone(), font(14.), colors.fg, f32::INFINITY)
                .size()
                .x
                + 42.;
            let width = natural.clamp(92., 172.).min(ui.available_width().max(64.));
            let b = picker(ui, &current, width, colors.hover, colors.fg).on_hover_text(&current);
            let id = Id::new(("model", t.p.id, t.p.chat));
            if b.clicked() {
                ui.memory_mut(|m| m.toggle_popup(id));
            }
            if ui.is_enabled() {
                popup::popup_above_or_below_widget(
                    ui,
                    id,
                    &b,
                    AboveOrBelow::Above,
                    popup::PopupCloseBehavior::CloseOnClickOutside,
                    |ui| {
                        ui.set_width(224.);
                        let mut pick = None;
                        ScrollArea::vertical().max_height(280.).show(ui, |ui| {
                            for name in
                                std::iter::once("").chain(t.models.iter().map(|m| m.name.as_str()))
                            {
                                let title = if name.is_empty() { "Авто" } else { name };
                                if ui.selectable_label(current == title, title).clicked() {
                                    pick = Some(name.to_owned());
                                }
                            }
                        });
                        if let Some(name) = pick {
                            t.set_model(name);
                            ui.memory_mut(|m| m.close_popup());
                        }
                    },
                );
            }
        },
    );
}
fn study_menu(ui: &mut Ui, t: &mut Session) {
    let c = Palette::ui(ui);
    let enabled = t.p.study != study::Study::Off;
    let name = if enabled {
        t.p.study.name()
    } else {
        "Режим обучения"
    };
    let b = picker(
        ui,
        name,
        if enabled { 211. } else { 163. },
        if enabled { c.selected } else { c.hover },
        if enabled { c.accent } else { c.fg },
    );
    let id = ui.id().with("study");
    if b.clicked() {
        ui.memory_mut(|m| m.toggle_popup(id));
    }
    if !ui.is_enabled() {
        return;
    }
    popup::popup_above_or_below_widget(
        ui,
        id,
        &b,
        AboveOrBelow::Above,
        popup::PopupCloseBehavior::CloseOnClickOutside,
        |ui| {
            ui.set_width(359.);
            for mode in study::Study::ALL {
                if menu_item(
                    ui,
                    mode == t.p.study,
                    icon_for("\u{e82d}", "✎"),
                    mode.name(),
                    &[mode.hint()],
                ) {
                    t.p.study = mode;
                    ui.memory_mut(|m| m.close_popup());
                }
            }
        },
    );
}
fn skill_row(ui: &mut Ui, skill: &Value) -> bool {
    let c = Palette::ui(ui);
    let name = s(&skill["name"]);
    let description = s(&skill["description"]);
    let path = s(&skill["path"]);
    let response = ui
        .horizontal_top(|ui| {
            let width = (ui.available_width() - 126.).max(40.);
            ui.allocate_ui_with_layout(vec2(width, 36.), Layout::top_down(Align::Min), |ui| {
                ui.set_width(width);
                ui.spacing_mut().item_spacing.y = 4.;
                ui.add(Label::new(title(&name, 15.)).truncate())
                    .on_hover_text(format!("{name}\n{path}"));
                if !description.is_empty() {
                    ui.add(Label::new(label(short(&description, 135), 13., c.dim)).wrap())
                        .on_hover_text(description);
                }
            });
            ui.with_layout(Layout::right_to_left(Align::Min), |ui| {
                ui.add_sized(
                    [114., 32.],
                    Button::new(label("Прикрепить", 13., c.accent))
                        .fill(c.selected)
                        .corner_radius(8),
                )
                .on_hover_cursor(CursorIcon::PointingHand)
            })
            .inner
        })
        .inner;
    response.clicked()
}

fn skills_dialog(ctx: &Context, t: &mut Session) {
    let mut close = false;
    let modal = Modal::new(Id::new(("skills", t.p.id)))
        .frame(Frame::new().fill(Palette::of(ctx.style().visuals.dark_mode).card).corner_radius(18).inner_margin(20))
        .show(ctx, |ui| {
            let c = Palette::ui(ui);
            ui.set_width((ctx.screen_rect().width()-72.).clamp(280.,550.));
            ui.spacing_mut().item_spacing.y = 9.;
            ui.horizontal(|ui| {
                ui.label(title("Навыки Codex",20.));
                ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                    close = ui.button("Закрыть").on_hover_cursor(CursorIcon::PointingHand).clicked();
                });
            });
            ui.add(Label::new(label("Установка в .agents/skills текущего проекта",13.,c.dim)).truncate())
                .on_hover_text(t.project_path().display().to_string());
            if let Some(path)=t.skills.offered.clone() {
                ui.label(label("Папка для установки",13.,c.dim));
                ui.add(Label::new(path.display().to_string()).truncate()).on_hover_text(path.display().to_string());
                ui.label("Проверьте SKILL.md и скрипты. После установки Codex сможет применять навык в этом проекте. Содержимое инструкций может попасть в запрос к модели.");
                ui.horizontal_wrapped(|ui| {
                    if ui.button("Отмена").clicked() {t.skills.offered=None;}
                    if ui.button("Установить в проект").clicked() {
                        t.skills.offered=None;
                        match skills::install(&path,t.project_path()){
                            Ok(_)=>{t.skills.status="Папка установлена. Проверьте список навыков.".into();t.refresh_skills();}
                            Err(e)=>t.skills.status=e,
                        }
                    }
                });
            } else {
                ui.horizontal_wrapped(|ui| {
                    if ui.button("Установить из папки…").on_hover_cursor(CursorIcon::PointingHand).clicked() {
                        t.skills.offered=rfd::FileDialog::new().set_title("Выберите папку с SKILL.md").pick_folder();
                    }
                    if ui.add_enabled(t.skills.pending.is_none(),Button::new("Обновить")).on_hover_cursor(CursorIcon::PointingHand).clicked() {
                        t.skills.status.clear();
                        t.refresh_skills();
                    }
                });
                ui.separator();
                if t.skills.pending.is_some() {ui.spinner();}
                else if t.skills.items.is_empty() {ui.label("Нет доступных навыков");}
                let mut selected=None;
                ScrollArea::vertical().auto_shrink([false,true]).max_height((ctx.screen_rect().height()-270.).clamp(96.,420.)).show(ui,|ui|{
                    for (i,skill) in t.skills.items.iter().enumerate() {
                        if i>0 {ui.separator();}
                        if ui.push_id(i,|ui| skill_row(ui,skill)).inner {
                            selected=Some(serde_json::json!({"type":"skill","name":skill["name"],"path":skill["path"]}));
                        }
                    }
                });
                if selected.is_some(){t.skills.selected=selected;close=true;}
            }
            if !t.skills.status.is_empty(){ui.label(label(short(&t.skills.status,200),13.,c.accent));}
        });
    if close || modal.should_close() {
        t.skills.open = false;
        t.skills.offered = None;
    }
}

fn attach_menu(ui: &mut Ui, t: &mut Session) {
    let b = ui
        .add(
            Button::new(RichText::new(icon_for("\u{e723}", "+")).font(symbol(16.)))
                .min_size(Vec2::splat(34.))
                .corner_radius(9),
        )
        .on_hover_text("Прикрепить фото или вставить скриншот · Ctrl+V");
    let id = ui.id().with("attachments");
    if b.clicked() {
        ui.memory_mut(|m| m.toggle_popup(id));
    }
    if !ui.is_enabled() {
        return;
    }
    popup::popup_above_or_below_widget(
        ui,
        id,
        &b,
        AboveOrBelow::Above,
        popup::PopupCloseBehavior::CloseOnClickOutside,
        |ui| {
            ui.set_width(237.);
            let result = if menu_item(ui, false, icon_for("\u{eb9f}", "▧"), "Выбрать фото…", &[])
            {
                Some(t.photos.choose(ui.ctx()))
            } else if menu_item(
                ui,
                false,
                icon_for("\u{e77f}", "▧"),
                "Вставить скриншот",
                &[],
            ) {
                Some(t.photos.paste(ui.ctx(), false))
            } else {
                None
            };
            if let Some(r) = result {
                if let Err(e) = r {
                    t.error = e;
                }
                ui.memory_mut(|m| m.close_popup());
            }
        },
    );
}
fn attachments(ui: &mut Ui, t: &mut Session) {
    if t.photos.loading() {
        ui.horizontal(|ui| {
            ui.spinner();
            ui.label("Подготовка фото…");
        });
    }
    if !t.photos.files.is_empty() {
        let mut remove = None;
        ui.horizontal_wrapped(|ui| {
            for (i, p) in t.photos.files.iter().enumerate() {
                ui.push_id(i, |ui| {
                    let size = p.thumb.size_vec2();
                    let preview = size * (54. / size.max_elem());
                    ui.image((p.thumb.id(), preview)).on_hover_text(&p.name);
                    if ui.small_button("×").on_hover_text("Убрать фото").clicked() {
                        remove = Some(i);
                    }
                });
            }
        });
        if let Some(i) = remove {
            t.photos.files.remove(i);
        }
    }
    if !t.p.chat {
        if let Some(active) = &t.skills.selected {
            let name = format!("Навык · {}   ×", short(&s(&active["name"]), 36));
            if ui
                .small_button(name)
                .on_hover_text("Убрать навык из отправки")
                .clicked()
            {
                t.skills.selected = None;
            }
        }
    }
}

fn composer(ui: &mut Ui, t: &mut Session) {
    t.photos.poll(&mut t.error);
    if !t.skills.open && ui.is_enabled() {
        let files = ui.input(|i| {
            i.raw
                .dropped_files
                .iter()
                .filter_map(|f| f.path.clone())
                .collect::<Vec<_>>()
        });
        if !files.is_empty() {
            if let Err(e) = t.photos.paths(ui.ctx(), files) {
                t.error = e;
            }
        }
    }

    let colors = Palette::ui(ui);
    if let Some(req) = t.approvals.first() {
        let p = &req["params"];
        ui.label(title("Codex запрашивает разрешение", 16.));
        ScrollArea::vertical().max_height(100.).show(ui, |ui| {
            ui.label(
                p["reason"]
                    .as_str()
                    .unwrap_or("Проверьте действие перед подтверждением."),
            );
            ui.monospace(
                p["command"]
                    .as_str()
                    .or(p["grantRoot"].as_str())
                    .unwrap_or("Изменить файлы проекта"),
            );
        });
        ui.horizontal(|ui| {
            if ui.button("Отклонить").clicked() {
                t.approval(false)
            } else if ui.button("Разрешить один раз").clicked() {
                t.approval(true)
            }
        });
    }
    if !t.error.is_empty() {
        ui.horizontal_wrapped(|ui| {
            ui.colored_label(colors.warn, &t.error);
            if ui.small_button("Скрыть").clicked() {
                t.error.clear();
            }
        });
    }
    if t.busy && t.live.started.is_none() {
        ui.horizontal(|ui| {
            ui.spinner();
            ui.label(label("Загружаю историю…", 13., colors.dim));
        });
    }
    let mut submit = false;
    Frame::new()
        .fill(colors.card)
        .stroke(Stroke::new(1.0_f32, colors.line))
        .corner_radius(19)
        .inner_margin(14)
        .show(ui, |ui| {
            ui.set_width(ui.available_width());
            ui.horizontal(|ui| {
                ui.set_height(34.);
                ui.add_enabled_ui(!t.photos.loading(), |ui| attach_menu(ui, t));
                if t.p.assistant.is_some() {
                    if ui.add_enabled(!t.busy && t.draft.is_empty(), Button::new("Два помощника"))
                        .on_hover_text("Добавить просьбу о параллельной работе. Дополнительный расход лимитов Codex.")
                        .clicked() {
                        t.draft = "Поручи двум независимым помощникам параллельно выполнить задачу и сравни их результаты. Задача — ".into();
                    }
                } else if t.p.chat {
                    ui.add_enabled_ui(!t.busy, |ui| study_menu(ui, t));
                } else {
                    ui.add_enabled_ui(!t.busy, |ui| folder_button(ui, t, false));
                }
                ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                    if ui
                        .add(
                            Button::new(label("Браузер", 14., colors.accent))
                                .corner_radius(9)
                                .fill(colors.selected),
                        )
                        .on_hover_text("Открыть встроенный браузер")
                        .clicked()
                    {
                        t.preview.open = true;
                        ui.ctx().request_repaint();
                    }
                    if !t.p.chat {
                        if !t.preview.detected.is_empty()
                            && ui
                                .button("Открыть сайт")
                                .on_hover_text(&t.preview.detected)
                                .clicked()
                        {
                            t.preview.show_detected();
                            ui.ctx().request_repaint();
                        }
                        if ui
                            .add_enabled(!t.busy, Button::new("Навыки").corner_radius(9))
                            .clicked()
                        {
                            t.skills.open = true;
                            t.skills.status.clear();
                            t.refresh_skills();
                        }
                    }
                });
            });
            if !t.p.chat && t.p.project.is_none() {
                ui.label(label("Сейчас в папке профиля", 12., colors.dim))
                    .on_hover_text(t.project_path().display().to_string());
            }
            attachments(ui, t);
            let running = t.task_running();
            ScrollArea::vertical()
                .max_height(105.)
                .id_salt(("draft", t.p.chat))
                .show(ui, |ui| {
                    let response = crate::selection::edit(
                        ui,
                        TextEdit::multiline(&mut t.draft)
                            .id_salt(("text", t.p.id, t.p.chat, t.p.assistant))
                            .return_key(KeyboardShortcut::new(Modifiers::SHIFT, Key::Enter))
                            .desired_rows(2)
                            .desired_width(f32::INFINITY)
                            .frame(false)
                            .font(font(16.))
                            .hint_text(label(
                                if running {
                                    "Добавьте уточнение к текущей задаче…"
                                } else if t.p.chat {
                                    "Напишите сообщение…"
                                } else {
                                    "Поручите задачу Codex…"
                                },
                                16.,
                                colors.dim,
                            )),
                    );
                    let pasted_image = ui.input(|input| {
                        input.raw.events.iter().any(|event| {
                            #[cfg(windows)]
                            return matches!(
                                event,
                                Event::Key {
                                    key: Key::Paste,
                                    pressed: true,
                                    repeat: false,
                                    ..
                                }
                            );
                            #[cfg(not(windows))]
                            matches!(event,
                            Event::Key {key,physical_key,pressed:false,modifiers,..}
                            if modifiers.ctrl && (*key == Key::V || *physical_key == Some(Key::V)))
                        })
                    });
                    if pasted_image
                        && (response.has_focus() || !ui.ctx().wants_keyboard_input())
                        && !t.skills.open
                        && ui.is_enabled()
                    {
                        if let Err(e) = t.photos.paste(ui.ctx(), true) {
                            t.error = e;
                        }
                    }
                    if response.has_focus()
                        && t.can_submit()
                        && !t.skills.open
                        && ui.is_enabled()
                        && ui.input_mut(|i| i.consume_key(Modifiers::NONE, Key::Enter))
                    {
                        submit = true;
                    }
                });
            ui.horizontal(|ui| {
                ui.set_height(34.);
                if t.p.chat {
                    ui.label(label(
                        if ui.available_width() < 600. {
                            "Лимиты Codex"
                        } else {
                            "Без проекта · лимиты Codex"
                        },
                        13.,
                        colors.dim,
                    ));
                } else {
                    ui.add_enabled_ui(!t.busy, |ui| {
                        access_menu(ui, t);
                    });
                }
                model_and_send(ui, t, &mut submit);
            });
        });
    if submit {
        t.submit();
        ui.ctx().request_repaint();
    }
}
fn browser_panel(ui: &mut Ui, t: &mut Session) {
    let colors = Palette::ui(ui);
    let b = &mut t.preview;
    ui.horizontal(|ui| {
        if ui
            .button(if t.p.chat {
                "К чату"
            } else {
                "К задаче"
            })
            .clicked()
        {
            b.open = false;
        }
        for (action, icon, desc) in [
            (-1, icon_for("\u{e72b}", "←"), "Назад"),
            (1, icon_for("\u{e72a}", "→"), "Вперёд"),
            (0, icon_for("\u{e72c}", "↻"), "Обновить"),
        ] {
            if ui
                .add_enabled(
                    b.loaded(),
                    Button::new(RichText::new(icon).font(symbol(15.))),
                )
                .on_hover_text(desc)
                .clicked()
            {
                b.navigate(action);
            }
        }
        let addr = crate::selection::edit(
            ui,
            TextEdit::singleline(&mut b.address)
                .hint_text("example.com или localhost:5173")
                .desired_width((ui.available_width() - 107.).max(95.))
                .margin(vec2(8., 6.)),
        );
        if ui.button("Открыть").clicked()
            || (addr.lost_focus() && ui.input(|i| i.key_pressed(Key::Enter)))
        {
            b.go();
        }
    });
    if !b.error.is_empty() {
        ui.label(label(short(&b.error, 145), 13., colors.warn));
    }
    if !b.title.is_empty() {
        ui.label(label(short(&b.title, 65), 13., colors.dim));
    }
    if b.loaded() && ui.small_button("Закрыть браузер").clicked() {
        t.preview = Default::default();
        return;
    }
    b.area = Some(ui.available_rect_before_wrap());
    if !b.loaded() {
        ui.vertical_centered(|ui|{
            ui.add_space((ui.available_height()*0.32).max(0.));
            ui.label(title("Встроенный браузер",23.));
            ui.label(label("Введите адрес сайта и нажмите Enter.",14.,colors.dim));
            ui.add_space(12.);
            if t.p.chat { return; }
            let can=t.p.project.is_some() && !t.busy && t.draft.trim().is_empty() && t.photos.empty() && t.skills.selected.is_none();
            if ui.add_enabled(can,Button::new(label("Запустить через Codex",15.,Color32::WHITE)).fill(colors.primary).corner_radius(10).min_size(vec2(210.,38.)))
                .on_disabled_hover_text("Выберите папку проекта, завершите задачу и освободите поле ввода").clicked(){
                t.preview.open=false;t.preview.awaiting=true;t.preview.detected.clear();
                t.draft="Запусти веб-проект в рабочей папке локально. Если сервер уже запущен, используй его. Проверь доступность страницы и верни точный URL с localhost или 127.0.0.1. Внешний браузер не открывай.".into();
                t.submit();
            }
            ui.label(label("Запуск отправит задачу в Codex с выбранными правами.",12.,colors.dim));
            if t.p.project.is_none(){ui.add_enabled_ui(!t.busy,|ui|folder_button(ui,t,false));}
        });
    }
}
fn dots_panel(ui: &mut Ui, dots: &mut crate::browser::Preview) {
    let url = crate::browser::DOTS_URL;
    ui.horizontal_wrapped(|ui| {
        if ui.button("Назад").clicked() {
            dots.open = false;
        }
        if ui.button("К Dots").clicked() {
            dots.address = url.into();
            dots.go();
        }
        if ui.button("Открыть в браузере").clicked() {
            ui.ctx().open_url(OpenUrl::new_tab(url));
        }
        if ui.button("Закрыть Dots").clicked() {
            *dots = Default::default();
        }
    });
    if !dots.open {
        return;
    }
    if let Ok(page) = url::Url::parse(&dots.address) {
        ui.label(label(
            format!(
                "Отдельный вход в ChatGPT · {}",
                page.origin().ascii_serialization()
            ),
            13.,
            Palette::ui(ui).dim,
        ));
    }
    if !dots.error.is_empty() {
        ui.colored_label(Palette::ui(ui).warn, &dots.error);
    }
    dots.area = Some(ui.available_rect_before_wrap());
}

fn assistant_header(ui: &mut Ui, t: &mut Session, id: Uuid) {
    let colors = Palette::ui(ui);
    let name =
        t.p.dots
            .iter()
            .find(|d| d.id == id)
            .map(|d| {
                if d.name.trim().is_empty() {
                    "Dot"
                } else {
                    &d.name
                }
            })
            .unwrap_or("Помощник")
            .to_owned();
    ui.horizontal_wrapped(|ui| {
        let (r, _) = ui.allocate_exact_size(vec2(38., 38.), Sense::hover());
        ui.painter().circle_filled(r.center(), 18., colors.selected);
        for i in -1..=1 {
            let dy = if t.busy {
                ui.ctx()
                    .request_repaint_after(std::time::Duration::from_millis(40));
                (ui.input(|s| s.time) as f32 * 5. + i as f32).sin() * 3.
            } else {
                0.
            };
            ui.painter()
                .circle_filled(r.center() + vec2(8. * i as f32, dy), 2.6, colors.accent);
        }
        ui.add_enabled_ui(!t.busy, |ui| {
            if id == session::PERSONAL {
                ui.label(title(&name, 18.));
            } else {
                let mut selected = id;
                ComboBox::from_id_salt("my-dots")
                    .selected_text(short(&name, 24))
                    .show_ui(ui, |ui| {
                        for dot in &t.p.dots {
                            ui.selectable_value(&mut selected, dot.id, short(&dot.name, 32));
                        }
                    });
                if selected != id {
                    t.assistant_mode(selected);
                }
                if ui.button("+ Создать").clicked() {
                    t.add_dot();
                }
            }
        });
        ui.label(label("Лимиты Codex", 13., colors.dim));
    });
    ui.push_id(id, |ui| {
        CollapsingHeader::new(if id == session::PERSONAL {
            "Личные инструкции"
        } else {
            "Имя и роль"
        })
        .default_open(id != session::PERSONAL && t.thread.is_empty())
        .show(ui, |ui| {
            let instructions = if let Some(dot) = t.p.dots.iter_mut().find(|d| d.id == id) {
                ui.add(
                    TextEdit::singleline(&mut dot.name)
                        .hint_text("Имя")
                        .char_limit(48),
                );
                &mut dot.role
            } else {
                &mut t.p.instructions
            };
            ui.add(
                TextEdit::multiline(instructions)
                    .desired_width(f32::INFINITY)
                    .desired_rows(2)
                    .hint_text(
                        "Например, проверяй мои планы, отмечай риски и предлагай следующий шаг.",
                    ),
            );
            ui.label(label(
                "Сохраняется в этом профиле и применяется со следующего запроса.",
                12.,
                colors.dim,
            ));
        });
    });
    ui.separator();
}

fn chat(ui: &mut Ui, t: &mut Session) {
    #[cfg(windows)]
    if t.desktop_dot.open {
        if ui.small_button("Открыть веб-версию Dot").clicked() {
            t.desktop_dot.open = false;
            t.dots.show_dots();
            return;
        }
        ui.push_id(t.p.id, |ui| t.desktop_dot.render(ui));
        return;
    }
    if t.dots.open {
        dots_panel(ui, &mut t.dots);
        return;
    }
    if t.preview.open {
        browser_panel(ui, t);
        return;
    }
    let colors = Palette::ui(ui);
    if let Some(id) = t.p.assistant {
        assistant_header(ui, t, id);
    } else if t.p.chat
        && ui
            .add(
                Button::new(label("Открыть ChatGPT в браузере ↗", 13., colors.accent)).frame(false),
            )
            .on_hover_text("В браузере используется его собственная учётная запись")
            .clicked()
    {
        ui.ctx().open_url(OpenUrl::new_tab("https://chatgpt.com/"));
    }
    let pad = ((ui.available_width() - 780.) / 2.).max(0.) as i8;
    TopBottomPanel::bottom(Id::new(("composer", t.p.id, t.p.chat)))
        .show_separator_line(false)
        .frame(Frame::new().inner_margin(Margin::symmetric(pad, 3)))
        .show_inside(ui, |ui| {
            composer(ui, t);
        });
    if t.messages.is_empty() && !t.busy {
        ui.vertical_centered(|ui| {
            ui.add_space((ui.available_height() / 2. - 68.).max(0.));
            let (r, _) = ui.allocate_exact_size(vec2(80., 62.), Sense::hover());
            mark(ui.painter(), r.center(), 30.);
            ui.add_space(6.);
            ui.label(title(
                if t.p.assistant.is_some() {
                    "Какую задачу поручим?"
                } else if t.p.chat {
                    "О чём поговорим?"
                } else {
                    "Что будем создавать?"
                },
                27.,
            ));
            if t.p.chat {
                ui.label(label(
                    if t.p.assistant.is_some() {
                        "Встроенный движок · без приложения Codex"
                    } else {
                        "Беседа через Codex без подключения проекта"
                    },
                    14.,
                    colors.dim,
                ));
            }
        });
    } else {
        Frame::new()
            .inner_margin(Margin::symmetric(pad, 4))
            .show(ui, |ui| {
                let scroll = ScrollArea::vertical()
                    .id_salt(("messages", &t.thread))
                    .stick_to_bottom(true)
                    .auto_shrink([false, false])
                    .show(ui, |ui| {
                        if t.next_page.is_some()
                            && !t.busy
                            && ui.button("Предыдущие сообщения").clicked()
                        {
                            t.history();
                        }
                        transcript(ui, t);
                        if !t.live.phase.is_empty() {
                            ui.add_space(6.);
                            ui.horizontal(|ui| {
                                let elapsed = if let Some(start) = t.live.started {
                                    let (rect, _) =
                                        ui.allocate_exact_size(vec2(24., 16.), Sense::hover());
                                    if ui.is_rect_visible(rect) {
                                        let time = ui.input(|i| i.time);
                                        for i in 0..3 {
                                            let pulse = ((time * 5.5 - i as f64 * 0.9).sin() * 0.5
                                                + 0.5)
                                                as f32;
                                            let center = rect.left_center()
                                                + vec2(4. + 8. * i as f32, 1. - 2. * pulse);
                                            ui.painter().circle_filled(
                                                center,
                                                2.25,
                                                colors.accent.gamma_multiply(0.35 + 0.65 * pulse),
                                            );
                                        }
                                        ui.ctx().request_repaint_after(
                                            std::time::Duration::from_millis(32),
                                        );
                                    }
                                    start.elapsed()
                                } else {
                                    t.live.elapsed
                                };
                                let status = if !t.approvals.is_empty() {
                                    "Жду разрешения…"
                                } else {
                                    t.live.phase
                                };
                                ui.label(label(
                                    format!(
                                        "{status}   ·   {}:{:02}",
                                        elapsed.as_secs() / 60,
                                        elapsed.as_secs() % 60
                                    ),
                                    13.,
                                    if t.live.failed {
                                        colors.warn
                                    } else {
                                        colors.dim
                                    },
                                ));
                            });
                        }
                        if std::mem::take(&mut t.live.jump) {
                            ui.scroll_to_cursor_animation(
                                Some(Align::BOTTOM),
                                style::ScrollAnimation::none(),
                            );
                        }
                    });
                if scroll.content_size.y - scroll.inner_rect.height() - scroll.state.offset.y > 48.
                {
                    let r = Rect::from_center_size(
                        scroll.inner_rect.center_bottom() - vec2(0., 20.),
                        vec2(156., 30.),
                    );
                    if ui
                        .put(
                            r,
                            Button::new(label("К последним ↓", 13., Color32::WHITE))
                                .fill(colors.primary)
                                .corner_radius(15),
                        )
                        .clicked()
                    {
                        t.live.jump = true;
                        ui.ctx().request_repaint();
                    }
                }
            });
    }
}
fn is_action(v: &Value) -> bool {
    matches!(
        v["type"].as_str(),
        Some(
            "commandExecution"
                | "fileChange"
                | "mcpToolCall"
                | "dynamicToolCall"
                | "webSearch"
                | "collabAgentToolCall"
        )
    )
}
fn transcript(ui: &mut Ui, t: &mut Session) {
    let fresh = t.live.fresh_message.take();
    let mut i = 0;
    while i < t.messages.len() {
        let v = &t.messages[i];
        let key = (&t.thread, v["id"].as_str().unwrap_or_default(), i);
        if (!t.p.chat || t.p.assistant.is_some()) && is_action(v) {
            let size = t.messages[i..].iter().take_while(|m| is_action(m)).count();
            ui.push_id(key, |ui| action_group(ui, &t.messages[i..i + size]));
            i += size;
        } else {
            let recent = fresh.as_deref().is_some_and(|id| v["id"] == id);
            let images = t
                .thumbnails
                .get(key.1)
                .map(Vec::as_slice)
                .unwrap_or_default();
            ui.push_id(key, |ui| message(ui, v, t.p.chat, recent, images));
            i += 1;
        }
    }
}
fn action_group(ui: &mut Ui, actions: &[Value]) {
    let colors = Palette::ui(ui);
    let running = actions.iter().any(|a| a["live"] == true);
    let failures = actions.iter().filter(|a| action_failed(a)).count();
    let mut parts = Vec::new();
    for (kind, active, done) in [
        ("fileChange", "Изменяю файлы", "Правки файлов"),
        ("commandExecution", "Выполняю команды", "Команды"),
        ("webSearch", "Ищу в интернете", "Поиск"),
        (
            "collabAgentToolCall",
            "Работа с помощниками",
            "Действия помощников",
        ),
        ("tools", "Использую инструменты", "Инструменты"),
    ] {
        let matches = |v: &Value| {
            if kind == "tools" {
                matches!(v["type"].as_str(), Some("mcpToolCall" | "dynamicToolCall"))
            } else {
                v["type"] == kind
            }
        };
        let count = actions.iter().filter(|v| matches(v)).count();
        if count > 0 {
            let text = if actions.iter().any(|v| matches(v) && v["live"] == true) {
                active
            } else {
                done
            };
            parts.push(if count > 1 {
                format!("{text} ({count})")
            } else {
                text.to_string()
            });
        }
    }
    if actions.iter().any(|a| a["status"] == "declined") {
        parts.push("Отклонено".into());
    }
    if actions.iter().any(|a| a["status"] == "interrupted") {
        parts.push("Остановлено".into());
    }
    let id = ui.id().with("operations");
    let mut fold = collapsing_header::CollapsingState::load_with_default_open(ui.ctx(), id, false);
    let (rect, b) = ui.allocate_exact_size(vec2(ui.available_width(), 26.), Sense::click());
    let b = b.on_hover_cursor(CursorIcon::PointingHand);
    if b.clicked() {
        fold.toggle(ui);
    }
    let expanded = fold.is_open();
    let ink = if b.hovered() || running {
        colors.accent
    } else {
        colors.dim
    };
    let p = ui.painter();
    p.text(
        rect.left_center() + vec2(9., 0.),
        Align2::CENTER_CENTER,
        if actions.iter().any(|v| v["type"] == "fileChange") {
            icon_for("\u{e70f}", "✎")
        } else {
            icon_for("\u{e756}", ">_")
        },
        symbol(13.),
        ink,
    );
    let title = parts.join("  ·  ");
    p.with_clip_rect(rect.shrink2(vec2(22., 0.))).text(
        rect.left_center() + vec2(24., 0.),
        Align2::LEFT_CENTER,
        &title,
        font(13.),
        ink,
    );
    p.text(
        rect.right_center() - vec2(12., 0.),
        Align2::CENTER_CENTER,
        if expanded {
            icon_for("\u{e70e}", "⌃")
        } else {
            icon_for("\u{e70d}", "⌄")
        },
        symbol(11.),
        ink,
    );
    b.widget_info(|| WidgetInfo::labeled(WidgetType::Button, true, title.as_str()));
    let hint = if expanded {
        "Скрыть подробности"
    } else {
        "Показать команды, вывод и изменения"
    };
    if failures > 0 {
        b.on_hover_text(format!(
            "{hint}\nС ошибкой завершено {failures} из {}",
            actions.len()
        ));
    } else {
        b.on_hover_text(hint);
    }
    fold.show_body_unindented(ui, |ui| {
        ui.indent(id.with("details"), |ui| {
            for (i, item) in actions.iter().enumerate() {
                ui.push_id(i, |ui| activity(ui, item));
            }
        });
    });
}
#[derive(Clone, Copy, Default)]
struct Reveal {
    end: usize,
    credit: f64,
    at: f64,
}
impl Reveal {
    fn advance(&mut self, text: &str, now: f64) -> usize {
        use unicode_segmentation::UnicodeSegmentation;
        let dt = (now - self.at).clamp(0., 0.055);
        self.at = now;
        if self.end >= text.len() || !text.is_char_boundary(self.end) {
            self.end = text.len();
            self.credit = 0.;
            return self.end;
        }
        let tail = &text[self.end..];
        // A time budget avoids running faster at 144 Hz than at 60 Hz.
        let count = tail.graphemes(true).count();
        let speed = 76. + (count as f64 * 7.);
        self.credit += dt * speed;
        let show = (self.credit.floor() as usize).max(usize::from(self.end == 0));
        self.credit = (self.credit - show as f64).max(0.);
        if show == 0 {
            return self.end;
        }
        self.end += tail
            .grapheme_indices(true)
            .nth(show)
            .map_or(tail.len(), |(i, _)| i);
        self.end
    }
}
fn smooth<'a>(ui: &Ui, full: &'a str, live: bool, recent: bool) -> &'a str {
    let key = ui.id().with("reveal");
    let now = ui.input(|i| i.time);
    let Some(mut reveal) = ui.data(|d| d.get_temp::<Reveal>(key)).or_else(|| {
        (live || recent).then_some(Reveal {
            end: 0,
            at: now,
            credit: 0.,
        })
    }) else {
        return full;
    };
    let end = if !live && now - reveal.at > 0.5 {
        full.len()
    } else {
        reveal.advance(full, now)
    };
    if !live && end == full.len() {
        ui.data_mut(|d| d.remove::<Reveal>(key));
    } else {
        ui.data_mut(|d| d.insert_temp(key, reveal));
    }
    if end < full.len() {
        ui.ctx().request_repaint();
    }
    &full[..end]
}
fn message_images(ui: &mut Ui, images: &[crate::photos::Preview]) {
    let colors = Palette::ui(ui);
    for image in images {
        match image.get() {
            Some(Some(texture)) => {
                let size = texture.size_vec2();
                let scale = (ui.available_width() / size.x).min(1.);
                ui.add(Image::new((texture.id(), size * scale)).corner_radius(6));
            }
            Some(None) => {
                ui.label(label("Снимок недоступен в истории", 13., colors.dim));
            }
            None => {
                ui.spinner();
            }
        }
    }
}
fn message(ui: &mut Ui, v: &Value, chat: bool, recent: bool, images: &[crate::photos::Preview]) {
    let colors = Palette::ui(ui);
    match v["type"].as_str().unwrap_or_default() {
        "userMessage" => {
            let text = v["content"]
                .as_array()
                .into_iter()
                .flatten()
                .filter_map(|x| match x["type"].as_str() {
                    Some("image" | "localImage") => None,
                    Some("skill") => Some(format!("Навык · {}", s(&x["name"]))),
                    _ => x["text"]
                        .as_str()
                        .filter(|t| !study::Study::is_instruction(t))
                        .map(str::to_owned),
                })
                .collect::<Vec<_>>()
                .join("\n");
            ui.add_space(10.);
            Frame::new()
                .fill(if ui.visuals().dark_mode {
                    colors.card
                } else {
                    colors.hover
                })
                .corner_radius(13)
                .inner_margin(13)
                .show(ui, |ui| {
                    markdown::plain(ui, &text);
                    message_images(ui, images);
                    match v["addition"].as_str() {
                        Some("pending") => {
                            ui.label(label("Отправляю дополнение…", 12., colors.dim));
                        }
                        Some("accepted") => {
                            ui.label(label("✓ Дополнение принято", 12., colors.accent));
                        }
                        _ => {}
                    }
                    if v["unsent"] == true {
                        ui.horizontal(|ui| {
                            ui.label(label("Не отправлено", 13., colors.warn));
                            if ui.small_button("Копировать").clicked() {
                                ui.ctx().copy_text(text);
                            }
                        });
                    }
                });
        }
        "agentMessage" | "plan" => {
            if v["text"].as_str().is_none_or(str::is_empty) {
                return;
            }
            ui.add_space(6.);
            ui.label(label(
                if v["type"] == "plan" {
                    "План"
                } else if chat {
                    "Ассистент"
                } else {
                    "Codex"
                },
                13.,
                colors.fg,
            ));
            let full = v["text"].as_str().unwrap_or("");
            let text = smooth(ui, full, v["live"] == true, recent);
            let streaming = v["live"] == true || text.len() < full.len();
            markdown::show(ui, text, streaming);
            if !streaming {
                message_images(ui, images);
            }
            if !streaming
                && ui
                    .add(Button::new(label("Копировать", 12., colors.dim)).frame(false))
                    .clicked()
            {
                ui.ctx().copy_text(full.into());
            }
        }
        "steps" => {
            ui.add_space(5.);
            ui.label(title("План", 14.));
            for step in v["steps"].as_array().into_iter().flatten() {
                let (glyph, ink) = match step["status"].as_str() {
                    Some("completed") => (icon_for("\u{e73e}", "✓"), colors.accent),
                    Some("inProgress") => (icon_for("\u{e768}", "▶"), colors.accent),
                    _ => (icon_for("\u{ea3a}", "○"), colors.dim),
                };
                ui.horizontal(|ui| {
                    ui.label(RichText::new(glyph).font(symbol(12.)).color(ink));
                    ui.label(label(
                        s(&step["step"]),
                        14.,
                        if step["status"] == "pending" {
                            colors.dim
                        } else {
                            colors.fg
                        },
                    ));
                });
            }
        }
        "commandExecution"
        | "fileChange"
        | "mcpToolCall"
        | "dynamicToolCall"
        | "webSearch"
        | "collabAgentToolCall"
            if !chat =>
        {
            activity(ui, v)
        }
        _ => {}
    }
}
fn action_failed(v: &Value) -> bool {
    v["live"] != true && v["status"] == "failed"
}
fn activity(ui: &mut Ui, v: &Value) {
    let colors = Palette::ui(ui);
    let kind = s(&v["type"]);
    let running = v["live"] == true;
    let cmd = v["command"].as_str().unwrap_or_default();
    let changes = v["changes"]
        .as_array()
        .map(Vec::as_slice)
        .unwrap_or_default();
    let name = match kind.as_str() {
        "commandExecution" => format!("Команда   {}", short(cmd, 45)),
        "fileChange" => format!(
            "Файлы   {}",
            if changes.len() == 1 {
                short(&s(&changes[0]["path"]), 46)
            } else {
                changes.len().to_string()
            }
        ),
        "webSearch" => format!("Поиск   {}", short(&s(&v["query"]), 50)),
        _ => format!("Инструмент   {}", short(&s(&v["tool"]), 42)),
    };
    let failed = action_failed(v);
    let mut result = if running {
        "В работе"
    } else if failed {
        "Ошибка"
    } else {
        match v["status"].as_str() {
            Some("declined") => "Отклонено",
            Some("interrupted") => "Остановлено",
            _ if v["exitCode"].as_i64().is_some_and(|c| c != 0) => "Завершено",
            Some("completed") => "Готово",
            _ => "",
        }
    }
    .to_string();
    if let Some(code) = v["exitCode"].as_i64() {
        result.push_str(&format!(" · код {code}"));
    }
    if let Some(ms) = v["durationMs"].as_u64().or_else(|| {
        v["completedAtMs"]
            .as_u64()?
            .checked_sub(v["startedAtMs"].as_u64()?)
    }) {
        result.push_str(&format!(" · {:.1} с", ms as f64 / 1000.));
    }
    let ink = if failed {
        colors.warn
    } else if running {
        colors.accent
    } else {
        colors.dim
    };
    let output = v["aggregatedOutput"].as_str().unwrap_or_default();
    let progress = v["progress"]
        .as_str()
        .or_else(|| v["error"]["message"].as_str())
        .unwrap_or_default();
    let details =
        !cmd.is_empty() || !output.is_empty() || !progress.is_empty() || !changes.is_empty();
    let text = label(format!("{name}    {result}"), 13., ink);
    if !details {
        ui.label(text);
        return;
    }
    CollapsingHeader::new(text)
        .id_salt("activity")
        .default_open(true)
        .show(ui, |ui| {
            if !cmd.is_empty() {
                crate::selection::label(ui, Label::new(RichText::new(cmd).monospace()));
            }
            if !progress.is_empty() {
                ui.label(label(short(progress, 240), 13., colors.dim));
            }
            if !output.is_empty() {
                Frame::new()
                    .fill(colors.side)
                    .inner_margin(9)
                    .corner_radius(8)
                    .show(ui, |ui| {
                        ui.set_width(ui.available_width());
                        ScrollArea::vertical()
                            .id_salt("terminal")
                            .stick_to_bottom(true)
                            .max_height(144.)
                            .show(ui, |ui| {
                                crate::selection::label(
                                    ui,
                                    Label::new(
                                        RichText::new(output.trim_end()).monospace().size(13.),
                                    )
                                    .wrap(),
                                );
                            });
                    });
            }
            for (i, f) in changes.iter().enumerate() {
                ui.push_id(i, |ui| {
                    ui.label(label(s(&f["path"]), 13., colors.accent));
                    if let Some(diff) = f["diff"].as_str() {
                        ScrollArea::vertical().max_height(160.).show(ui, |ui| {
                            crate::selection::label(
                                ui,
                                Label::new(RichText::new(diff).monospace().size(13.)).wrap(),
                            );
                        });
                    }
                });
            }
        });
}
#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;
    #[test]
    fn failed_command_does_not_label_the_whole_group_as_failed() {
        let actions = [
            json!({"type":"commandExecution","status":"completed","exitCode":1}),
            json!({"type":"commandExecution","status":"failed","exitCode":2}),
        ];
        assert!(!action_failed(&actions[0]));
        assert!(action_failed(&actions[1]));
        let ctx = Context::default();
        setup(&ctx, Default::default());
        let out = ctx.run(RawInput::default(), |ctx| {
            CentralPanel::default().show(ctx, |ui| action_group(ui, &actions));
        });
        assert!(out
            .shapes
            .iter()
            .any(|s| matches!(&s.shape,Shape::Text(txt) if txt.galley.text()=="Команды (2)")));
    }
    #[test]
    fn reveal_keeps_unicode_and_finishes() {
        let mut r = Reveal::default();
        let reply = "👩‍💻Привет, мир!";
        let end = r.advance(reply, 0.);
        assert_eq!(&reply[..end], "👩‍💻");
        for i in 1..=16 {
            r.advance(reply, i as f64 / 60.);
        }
        assert_eq!(r.end, reply.len());
        let long = "я".repeat(2000);
        let mut burst = Reveal::default();
        assert_eq!(burst.advance(&long, 0.), 2);
        for i in 1..=90 {
            burst.advance(&long, i as f64 / 60.);
        }
        assert_eq!(burst.end, long.len());
    }
    #[test]
    fn reveal_pacing_is_independent_of_refresh_rate() {
        let reply = "ы".repeat(240);
        let sample = |hz: usize| {
            let mut r = Reveal::default();
            for frame in 0..=hz / 4 {
                r.advance(&reply, frame as f64 / hz as f64);
            }
            r.end / 2
        };
        assert!(sample(60).abs_diff(sample(144)) <= 4);
    }
    #[test]
    fn only_activity_is_collapsible() {
        for kind in ["commandExecution", "fileChange", "mcpToolCall", "webSearch"] {
            assert!(is_action(&json!({"type":kind})));
        }
        for kind in ["userMessage", "agentMessage", "plan", "steps"] {
            assert!(!is_action(&json!({"type":kind})));
        }
    }
    #[test]
    fn limit_display() {
        assert_eq!(remaining(&Value::Null), None);
        for (used, expected) in [
            (0., "100%"),
            (28., "72%"),
            (99.9, "<1%"),
            (100., "0%"),
            (101., "0%"),
        ] {
            assert_eq!(
                percent(remaining(&json!({"usedPercent":used})).unwrap()),
                expected
            );
        }
        assert_eq!(
            duration_label(&json!({"windowDurationMins":300}), "x"),
            "5 часов"
        );
        assert_eq!(reset_text(&json!({"resetsAt":0})), "Ожидаем обновления");
    }

    fn click_caption(d: &mut Desk, ctx: &Context, caption: &str) {
        let mut frame = |events| {
            ctx.run(
                RawInput {
                    events,
                    screen_rect: Some(Rect::from_min_size(Pos2::ZERO, vec2(840., 540.))),
                    ..Default::default()
                },
                |ctx| d.render(ctx),
            )
        };
        for _ in 0..3 {
            frame(vec![]);
        }
        let scene = frame(vec![]);
        let pos = scene
            .shapes
            .iter()
            .rev()
            .find_map(|s| match &s.shape {
                Shape::Text(txt) if txt.galley.text() == caption => {
                    Some(txt.pos + txt.galley.size() / 2.)
                }
                _ => None,
            })
            .unwrap_or_else(|| panic!("Missing {caption}"));
        frame(vec![Event::PointerMoved(pos)]);
        for pressed in [true, false] {
            frame(vec![Event::PointerButton {
                pos,
                button: PointerButton::Primary,
                pressed,
                modifiers: Modifiers::NONE,
            }]);
        }
    }

    #[test]
    fn delete_requires_confirmation_in_history_and_archive() {
        for archived in [false, true] {
            let ctx = Context::default();
            let mut d = Desk::new(&ctx, std::env::temp_dir(), Index::default());
            let mut t = Session::new(Profile::new());
            t.state = State::Ready;
            let item = json!({"name":"Пример","id":"one"});
            if archived {
                t.archive.threads.push(item);
                d.footer = Some(Footer::Archive);
            } else {
                t.threads.push(item);
            }
            d.tabs.push(t);
            for decision in ["Отмена", "Удалить чат"] {
                click_caption(&mut d, &ctx, "•••");
                click_caption(&mut d, &ctx, "Удалить…");
                assert!(d.footer == Some(Footer::Delete));
                assert!(!d.tabs[0].busy);
                click_caption(&mut d, &ctx, decision);
                assert_eq!(d.tabs[0].busy, decision == "Удалить чат");
            }
        }
    }

    #[test]
    fn notes_sync_and_forget() {
        let ctx = Context::default();
        let mut d = Desk::new(&ctx, std::env::temp_dir(), Index::default());
        d.tabs = vec![Session::new(Profile::new()), Session::new(Profile::new())];
        d.tabs[0].state = State::Ready;
        d.footer = Some(Footer::Memory);
        d.note_draft = "Пример общей заметки".into();
        click_caption(&mut d, &ctx, "Запомнить для всех");
        assert!(d
            .tabs
            .iter()
            .all(|t| t.memory.contains("Пример общей заметки")));
        click_caption(&mut d, &ctx, "Забыть");
        assert!(d.notes.is_empty() && d.tabs.iter().all(|t| t.memory.is_empty()));
    }

    fn ui_frame(ctx: &Context, t: &mut Session, events: Vec<Event>) -> FullOutput {
        ctx.run(
            RawInput {
                screen_rect: Some(Rect::from_min_size(Pos2::ZERO, vec2(840., 540.))),
                events,
                ..Default::default()
            },
            |ctx| {
                CentralPanel::default().show(ctx, |ui| chat(ui, t));
            },
        )
    }
    fn click(ctx: &Context, t: &mut Session, point: Pos2) {
        for pressed in [true, false] {
            ui_frame(
                ctx,
                t,
                vec![
                    Event::PointerMoved(point),
                    Event::PointerButton {
                        pos: point,
                        button: PointerButton::Primary,
                        pressed,
                        modifiers: Default::default(),
                    },
                ],
            );
        }
    }
    #[test]
    #[cfg(windows)]
    fn paste_one_screenshot_and_show_in_transcript() {
        use crate::photos::{paste_input, PASTE, TEST_CLIPBOARD};
        let ctx = Context::default();
        setup(&ctx, Default::default());
        let mut t = Session::new(Profile::new());
        t.state = State::Ready;
        for _ in 0..3 {
            ui_frame(&ctx, &mut t, vec![]);
        }
        click(&ctx, &mut t, pos2(180., 441.));
        let mut input = RawInput::default();
        input.events.push(Event::Paste("текст".into()));
        PASTE.set(true);
        paste_input(&mut input);
        assert_eq!(input.events.len(), 1);
        ui_frame(&ctx, &mut t, std::mem::take(&mut input.events));
        assert_eq!(t.draft, "текст");
        assert!(t.photos.empty());
        TEST_CLIPBOARD.set(Some("assets/spark-128.png".into()));
        PASTE.set(true);
        paste_input(&mut input);
        ui_frame(&ctx, &mut t, std::mem::take(&mut input.events));
        paste_input(&mut input);
        assert!(input.events.is_empty());
        let start = std::time::Instant::now();
        while t.photos.loading() {
            assert!(start.elapsed().as_secs() < 5);
            std::thread::sleep(std::time::Duration::from_millis(5));
            t.photos.poll(&mut t.error);
        }
        assert_eq!(t.photos.files.len(), 1);
        let tex = t.photos.files[0].thumb.id();
        t.submit();
        let output = ui_frame(&ctx, &mut t, vec![]);
        assert!(ctx
            .tessellate(output.shapes, output.pixels_per_point)
            .iter()
            .any(|p| matches!(&p.primitive, epaint::Primitive::Mesh(m) if m.texture_id==tex)));
    }
    #[test]
    fn enter_during_a_turn_sends_an_addition() {
        let ctx = Context::default();
        setup(&ctx, Default::default());
        let mut t = Session::new(Profile::new());
        t.state = State::Ready;
        t.thread = "thread".into();
        t.turn = "turn".into();
        t.busy = true;
        t.live.begin();
        for _ in 0..3 {
            ui_frame(&ctx, &mut t, vec![]);
        }
        click(&ctx, &mut t, pos2(180., 441.));
        ui_frame(&ctx, &mut t, vec![Event::Text("Уточнение".into())]);
        ui_frame(
            &ctx,
            &mut t,
            vec![Event::Key {
                key: Key::Enter,
                physical_key: Some(Key::Enter),
                pressed: true,
                repeat: false,
                modifiers: Modifiers::NONE,
            }],
        );
        assert_eq!(t.messages[0]["addition"], "pending");
        assert_eq!(t.turn, "turn");
        assert!(t.busy && t.draft.is_empty());
    }

    #[test]
    fn composer_enter_and_button_submit_before_server() {
        for via_enter in [true, false] {
            let ctx = Context::default();
            setup(&ctx, Default::default());
            let mut t = Session::new(Profile::new());
            t.state = State::Ready;
            for _ in 0..3 {
                ui_frame(&ctx, &mut t, vec![]);
            }
            click(&ctx, &mut t, pos2(180., 441.));
            ui_frame(&ctx, &mut t, vec![Event::Text("тест ввода".into())]);
            assert_eq!(t.draft, "тест ввода");
            if via_enter {
                ui_frame(
                    &ctx,
                    &mut t,
                    vec![Event::Key {
                        key: Key::Enter,
                        physical_key: Some(Key::Enter),
                        pressed: true,
                        repeat: false,
                        modifiers: Modifiers::NONE,
                    }],
                );
            } else {
                click(&ctx, &mut t, pos2(770., 493.));
            }
            assert!(t.busy, "Enter = {via_enter}");
            assert_eq!(t.messages.len(), 1);
            assert!(t.draft.is_empty());
            assert_eq!(t.messages[0]["content"][0]["text"], "тест ввода");
        }
    }
}

#[derive(Clone, Copy, PartialEq, Eq, Hash)]
pub(crate) enum Footer {
    Settings,
    Memory,
    Archive,
    Delete,
    About,
    Network,
}

pub struct DeleteTarget {
    profile: Uuid,
    id: String,
    name: String,
    archived: bool,
}

fn thread_name(thread: &Value) -> &str {
    thread["name"]
        .as_str()
        .filter(|s| !s.trim().is_empty())
        .or_else(|| thread["preview"].as_str().filter(|s| !s.trim().is_empty()))
        .unwrap_or("Без названия")
}

fn thread_menu(ui: &mut Ui, archived: bool) -> Option<ChatAction> {
    let c = Palette::ui(ui);
    let mut choice = None;
    ui.menu_button(label("•••", 13., c.dim), |ui| {
        ui.set_min_width(142.);
        let (caption, action) = if archived {
            ("Восстановить", ChatAction::Restore)
        } else {
            ("В архив", ChatAction::Archive)
        };
        if ui
            .button(caption)
            .on_hover_cursor(CursorIcon::PointingHand)
            .clicked()
        {
            choice = Some(action);
            ui.close_menu();
        }
        if ui
            .button(label("Удалить…", 14., c.warn))
            .on_hover_cursor(CursorIcon::PointingHand)
            .clicked()
        {
            choice = Some(ChatAction::Delete);
            ui.close_menu();
        }
    })
    .response
    .on_hover_cursor(CursorIcon::PointingHand)
    .on_hover_text("Действия с чатом");
    choice
}

impl Desk {
    fn thread_action(&mut self, choice: ChatAction, id: String, name: String, archived: bool) {
        let t = &mut self.tabs[self.active];
        if choice == ChatAction::Delete {
            self.delete_target = Some(DeleteTarget {
                profile: t.p.id,
                id,
                name,
                archived,
            });
            self.footer = Some(Footer::Delete);
        } else {
            t.change_thread(choice, &id, archived);
        }
    }

    fn archive_panel(&mut self, ui: &mut Ui) {
        let Some(t) = self.tabs.get_mut(self.active) else {
            return;
        };
        let colors = Palette::ui(ui);
        ui.label(title(
            if t.p.chat {
                "Архив бесед"
            } else {
                "Архив Codex"
            },
            20.,
        ));
        ui.label(label(short(t.p.name(), 46), 14., colors.dim));
        ui.separator();
        let mut action = None;
        let mut found = false;
        ScrollArea::vertical()
            .id_salt(("archive", t.p.id, t.p.chat))
            .auto_shrink([false, true])
            .max_height((ui.ctx().screen_rect().height() - 246.).clamp(90., 380.))
            .show(ui, |ui| {
                for thread in &t.archive.threads {
                    if !t.matches_mode(thread, t.p.chat, t.p.assistant) {
                        continue;
                    }
                    found = true;
                    let name = thread_name(thread);
                    ui.push_id(s(&thread["id"]), |ui| {
                        ui.horizontal(|ui| {
                            let width = (ui.available_width() - 44.).max(60.);
                            ui.allocate_ui_with_layout(
                                vec2(width, 30.),
                                Layout::left_to_right(Align::Center),
                                |ui| {
                                    ui.set_width(width);
                                    ui.add(Label::new(name).truncate())
                                        .on_hover_text(short(name, 200));
                                },
                            );
                            ui.add_enabled_ui(t.can_manage_threads(), |ui| {
                                if let Some(choice) = thread_menu(ui, true) {
                                    action = Some((choice, s(&thread["id"]), short(name, 100)));
                                }
                            });
                        });
                    });
                }
                if !found && !t.archive.loading && t.archive.error.is_empty() {
                    ui.label(label("В архиве этого режима нет чатов", 14., colors.dim));
                }
                if t.archive.loading {
                    ui.spinner();
                } else if t.archive.more.is_some() && ui.button("Загрузить ещё").clicked()
                {
                    t.load_archive(true);
                }
            });
        if !t.archive.error.is_empty() {
            ui.colored_label(colors.warn, short(&t.archive.error, 140));
        }
        if let Some((choice, id, name)) = action {
            self.thread_action(choice, id, name, true);
        }
    }
    fn memory_panel(&mut self, ui: &mut Ui) {
        let c = Palette::ui(ui);
        ui.label(title("Общая память", 21.));
        ui.label(label("Заметки хранятся на этом компьютере и отправляются с каждым запросом во всех профилях, в чате и Codex. Не добавляйте пароли и ключи.",14.,c.dim));
        ScrollArea::vertical()
            .id_salt("note-editor")
            .max_height(68.)
            .show(ui, |ui| {
                crate::selection::edit(
                    ui,
                    TextEdit::multiline(&mut self.note_draft)
                        .desired_rows(2)
                        .desired_width(f32::INFINITY)
                        .char_limit(500)
                        .margin(vec2(10., 8.))
                        .hint_text("Например, отвечай мне по-русски"),
                );
            });
        let note = self.note_draft.trim();
        let can_add =
            !note.is_empty() && self.notes.len() < 20 && !self.notes.iter().any(|v| v == note);
        ui.horizontal(|ui| {
            if ui
                .add_enabled(can_add, Button::new("Запомнить для всех"))
                .on_hover_cursor(CursorIcon::PointingHand)
                .clicked()
            {
                self.notes.push(self.note_draft.trim().to_owned());
                self.note_draft.clear();
                self.share_notes();
            }
            ui.label(label(
                format!("{} / 20 заметок", self.notes.len()),
                13.,
                c.dim,
            ));
            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                ui.label(label(
                    format!("{} / 500", self.note_draft.chars().count()),
                    13.,
                    c.dim,
                ));
            });
        });
        ui.separator();
        let mut remove = None;
        ScrollArea::vertical()
            .id_salt("notes")
            .max_height((ui.ctx().screen_rect().height() - 410.).clamp(72., 300.))
            .auto_shrink([false, true])
            .show(ui, |ui| {
                if self.notes.is_empty() {
                    ui.label(label(
                        "Пока нет заметок. Чаты автоматически не запоминаются.",
                        13.,
                        c.dim,
                    ));
                }
                for (i, note) in self.notes.iter().enumerate() {
                    if i > 0 {
                        ui.separator();
                    }
                    ui.horizontal_top(|ui| {
                        let width = (ui.available_width() - 94.).max(80.);
                        ui.allocate_ui_with_layout(
                            vec2(width, 28.),
                            Layout::top_down(Align::Min),
                            |ui| {
                                ui.set_width(width);
                                ui.add(Label::new(note).wrap());
                            },
                        );
                        if ui
                            .button(label("Забыть", 13., c.warn))
                            .on_hover_cursor(CursorIcon::PointingHand)
                            .clicked()
                        {
                            remove = Some(i);
                        }
                    });
                }
            });
        if let Some(i) = remove {
            self.notes.remove(i);
            self.share_notes();
        }
        ui.label(label(
            "Удаление заметки не меняет уже отправленные сообщения и историю.",
            12.,
            c.dim,
        ));
    }
    fn status_bar(&mut self, ctx: &Context, colors: Palette) {
        self.network.tick(ctx, self.show_country);
        TopBottomPanel::bottom("connection-status")
            .show_separator_line(false)
            .frame(
                Frame::new()
                    .fill(colors.side)
                    .inner_margin(Margin::symmetric(14, 3)),
            )
            .show(ctx, |ui| {
                ui.horizontal(|ui| {
                    ui.set_height(21.);
                    ui.spacing_mut().button_padding = vec2(4., 2.);
                    let value = self.network.rates.map_or_else(
                        || "Сеть".to_owned(),
                        |(rx, tx)| {
                            format!("↓ {}   ↑ {}  Мбит/с", network::rate(rx), network::rate(tx))
                        },
                    );
                    let country = if self.show_country {
                        self.network.country_label()
                    } else {
                        "Страна по IP"
                    };
                    let status = format!("{value}     ·     {country}");
                    if ui
                        .add(Button::new(label(status, 12., colors.dim)).frame(false))
                        .on_hover_cursor(CursorIcon::PointingHand)
                        .on_hover_text(
                            "Текущий приём и отдача на компьютере. Открыть параметры сети",
                        )
                        .clicked()
                    {
                        self.footer = Some(Footer::Network);
                    }
                    ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                        if ui
                            .add(Button::new(label("О приложении", 12., colors.dim)).frame(false))
                            .on_hover_cursor(CursorIcon::PointingHand)
                            .clicked()
                        {
                            self.footer = Some(Footer::About);
                        }
                        ui.separator();
                        let ink = if self.hide_emoji {
                            colors.accent
                        } else {
                            colors.dim
                        };
                        if ui
                            .add(
                                Button::new(label(
                                    if self.hide_emoji {
                                        "Без эмодзи  ✓"
                                    } else {
                                        "Без эмодзи"
                                    },
                                    12.,
                                    ink,
                                ))
                                .frame(false),
                            )
                            .on_hover_cursor(CursorIcon::PointingHand)
                            .on_hover_text(
                                "Скрыть эмодзи в ответах. Исходный текст и код сохранятся.",
                            )
                            .clicked()
                        {
                            self.hide_emoji = !self.hide_emoji;
                        }
                        if !self.notes.is_empty() {
                            ui.separator();
                            if ui
                                .add(
                                    Button::new(label(
                                        format!("Память · {}", self.notes.len()),
                                        12.,
                                        colors.accent,
                                    ))
                                    .frame(false),
                                )
                                .on_hover_cursor(CursorIcon::PointingHand)
                                .on_hover_text(
                                    "Общие заметки отправляются с запросами всех профилей",
                                )
                                .clicked()
                            {
                                self.footer = Some(Footer::Memory);
                            }
                        }
                    });
                });
            });
        ctx.data_mut(|d| d.insert_temp(Id::new("no-emoji"), self.hide_emoji));
        let Some(view) = self.footer else { return };
        let mut close = false;
        let modal=Modal::new(Id::new(("footer-dialog",view))).frame(Frame::new().fill(colors.card).corner_radius(18).inner_margin(24)).show(ctx,|ui|{
            ui.set_width(if matches!(view,Footer::Memory|Footer::Archive) {460.} else {390.});
            ui.spacing_mut().item_spacing.y=10.;
            match view {
                Footer::Memory=>self.memory_panel(ui),
                Footer::Archive=>self.archive_panel(ui),
                Footer::Delete=>{
                    if let Some((target,t))=self.delete_target.as_ref().zip(self.tabs.get_mut(self.active)).filter(|(target,t)|target.profile==t.p.id) {
                        ui.label(title("Удалить чат?",21.));
                        ui.label(label(short(t.p.name(),46),13.,colors.dim));
                        ui.label(format!("«{}»",target.name));
                        ui.label("Чат будет удалён из локальной истории этого профиля. Восстановить его из архива не получится. Файлы проекта сохранятся.");
                        ui.horizontal(|ui|{
                            if ui.button("Отмена").clicked(){close=true;}
                            ui.with_layout(Layout::right_to_left(Align::Center),|ui|{
                                if ui.add_enabled(t.can_manage_threads(),Button::new(label("Удалить чат",14.,colors.warn))).on_hover_cursor(CursorIcon::PointingHand).clicked(){
                                    t.change_thread(ChatAction::Delete,&target.id,target.archived);
                                    close=true;
                                }
                            });
                        });
                    } else {close=true;}
                }
                Footer::Settings => {
                    ui.spacing_mut().item_spacing.y=8.;
                    ui.label(title("Настройки",22.));
                    let mut enabled=!self.mute_notifications;
                    if ui.checkbox(&mut enabled,"Уведомлять о завершении работы").changed(){
                        self.mute_notifications=!enabled;
                    }
                    if ui.button(label(format!("Общая память  ·  {}",self.notes.len()),14.,colors.accent)).on_hover_cursor(CursorIcon::PointingHand).clicked(){
                        self.footer=Some(Footer::Memory);
                    }
                    ui.label(label("Тема",13.,colors.dim));
                    ui.horizontal_wrapped(|ui|{
                        for (choice, name) in [(Appearance::System,"Системная"),(Appearance::Light,"Светлая"),(Appearance::Dark,"Тёмная")] {
                            ui.selectable_value(&mut self.appearance,choice,name).on_hover_cursor(CursorIcon::PointingHand);
                        }
                    });
                    ui.separator();
                    ui.label(label("Шрифт интерфейса и переписки",13.,colors.dim));
                    for face in [theme::Typeface::Sans,theme::Typeface::Serif,theme::Typeface::Mono] {
                        if menu_item(ui, self.font==face, "Aa",face.name(), &[]) { self.font=face; }
                    }
                    Frame::new().fill(colors.selected).corner_radius(10).inner_margin(12).show(ui,|ui|{
                        ui.set_width(ui.available_width());
                        ui.label(title("Nexora Assist",16.));
                        ui.label(label("Чат и Codex · Пример текста 123",14.,colors.fg));
                    });
                }
                Footer::About=>{
                    ui.horizontal(|ui|{
                        let (r,_)=ui.allocate_exact_size(Vec2::splat(52.),Sense::hover());
                        mark(ui.painter(),r.center(),23.);
                        ui.vertical(|ui|{
                            ui.label(title("Nexora Assist",22.));
                            ui.label(label(format!("Версия {}  ·  {}",env!("CARGO_PKG_VERSION"),if cfg!(windows){"Windows x64"}else{"Linux x64"}),13.,colors.dim));
                        });
                    });
                    ui.separator();
                    ui.label(label("Автор и разработчик",13.,colors.dim));
                    ui.label(title("Roman Zhurakovskiy",18.));
                    ui.label(label("Nexora Assist объединяет общение с ChatGPT, работу над проектами в Codex и просмотр сайтов во встроенном браузере. Поддерживает несколько профилей ChatGPT.",14.,colors.dim));
                    ui.hyperlink_to("Репозиторий на GitHub","https://github.com/RZhurakovskiy/nexora-assist");
                    ui.label(label("Apache 2.0  ·  Графика Twemoji, CC BY 4.0",12.,colors.dim));
                }
                Footer::Network=>{
                    ui.label(title("Сеть",20.));
                    ui.label(label("Внизу показана текущая скорость приёма и отдачи всех приложений. При использовании VPN трафик может учитываться дважды.",14.,colors.dim));
                    ui.separator();
                    ui.checkbox(&mut self.show_country,"Показывать страну по внешнему IP");
                    ui.label(label("Cloudflare увидит ваш IP при включении и затем каждые 15 минут. Хранится только код страны в памяти. При VPN видна страна выхода.",13.,colors.dim));
                    if self.show_country {
                        ui.horizontal(|ui|{
                            ui.label(format!("Страна  ·  {}",self.network.country_label()));
                            if ui.small_button("Обновить").clicked(){self.network.refresh(ctx);}
                        });
                    }
                    ui.separator();
                    ui.label(label("Разовый замер загрузит 4 МиБ с Cloudflare. Результат зависит от маршрута и нагрузки.",13.,colors.dim));
                    if ui.add_enabled(!self.network.testing(),Button::new("Измерить скорость загрузки")).clicked(){self.network.measure(ctx);}
                    if self.network.testing(){ui.spinner();}
                    else if let Some(result)=self.network.measured{
                        match result {
                            Ok(speed)=>{ui.label(title(format!("{} Мбит/с",network::rate(speed)),17.));}
                            Err(())=>{ui.colored_label(colors.warn,"Замер недоступен. Повторите позже.");}
                        }
                    }
                }
            }
            if view!=Footer::Delete {
                ui.with_layout(Layout::right_to_left(Align::Center),|ui|{close=ui.button("Закрыть").clicked();});
            }
        });
        if self.footer == Some(view) && (close || modal.should_close()) {
            self.footer = if view == Footer::Delete
                && self
                    .delete_target
                    .take()
                    .is_some_and(|target| target.archived)
            {
                Some(Footer::Archive)
            } else {
                None
            };
            if view == Footer::Memory {
                self.note_draft.clear();
            }
        }
    }
}
