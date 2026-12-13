use eframe::egui::*;
use serde::{Deserialize, Serialize};

#[derive(Serialize, Deserialize, Default, PartialEq, Clone, Copy, Debug)]
#[serde(rename_all = "lowercase")]
pub enum Typeface {
    #[default]
    Sans,
    Serif,
    Mono,
}
impl Typeface {
    pub fn files(self) -> (&'static str, &'static str) {
        match (cfg!(windows), self) {
            (true, Self::Sans) => ("segoeui.ttf", "seguisb.ttf"),
            (true, Self::Serif) => ("georgia.ttf", "georgiab.ttf"),
            (true, Self::Mono) => ("consola.ttf", "consolab.ttf"),
            (false, Self::Sans) => ("DejaVuSans.ttf", "DejaVuSans-Bold.ttf"),
            (false, Self::Serif) => ("DejaVuSerif.ttf", "DejaVuSerif-Bold.ttf"),
            (false, Self::Mono) => ("DejaVuSansMono.ttf", "DejaVuSansMono-Bold.ttf"),
        }
    }
    pub fn name(self) -> &'static str {
        match (cfg!(windows), self) {
            (true, Self::Sans) => "Segoe UI",
            (true, Self::Serif) => "Georgia",
            (true, Self::Mono) => "Consolas",
            (false, Self::Sans) => "DejaVu Sans",
            (false, Self::Serif) => "DejaVu Serif",
            (false, Self::Mono) => "DejaVu Sans Mono",
        }
    }
}

#[derive(Serialize, Deserialize, Default, PartialEq, Clone, Copy)]
#[serde(rename_all = "lowercase")]
pub enum Appearance {
    #[default]
    System,
    Light,
    Dark,
}
impl Appearance {
    pub fn apply(self, ctx: &Context) {
        let (preference, window) = match self {
            Self::System => (ThemePreference::System, SystemTheme::SystemDefault),
            Self::Light => (ThemePreference::Light, SystemTheme::Light),
            Self::Dark => (ThemePreference::Dark, SystemTheme::Dark),
        };
        ctx.set_theme(preference);
        ctx.send_viewport_cmd(ViewportCommand::SetTheme(window));
        ctx.request_repaint();
    }
}

#[derive(Clone, Copy)]
pub struct Palette {
    pub bg: Color32,
    pub side: Color32,
    pub card: Color32,
    pub hover: Color32,
    pub selected: Color32,
    pub line: Color32,
    pub fg: Color32,
    pub dim: Color32,
    pub accent: Color32,
    pub primary: Color32,
    pub warn: Color32,
}
impl Palette {
    pub fn of(dark: bool) -> Self {
        use Color32 as C;
        if dark {
            Self {
                bg: C::from_rgb(25, 25, 25),
                side: C::from_rgb(30, 29, 31),
                card: C::from_rgb(39, 39, 39),
                hover: C::from_rgb(50, 50, 50),
                selected: C::from_rgb(57, 43, 83),
                line: C::from_rgb(62, 62, 62),
                fg: C::from_rgb(242, 242, 240),
                dim: C::from_rgb(190, 186, 197),
                accent: C::from_rgb(195, 168, 255),
                primary: C::from_rgb(108, 56, 204),
                warn: C::from_rgb(232, 169, 152),
            }
        } else {
            Self {
                bg: C::WHITE,
                side: C::from_rgb(248, 247, 248),
                card: C::WHITE,
                hover: C::from_rgb(239, 239, 237),
                selected: C::from_rgb(238, 230, 255),
                line: C::from_rgb(221, 221, 218),
                fg: C::from_rgb(34, 35, 34),
                dim: C::from_rgb(97, 90, 99),
                accent: C::from_rgb(108, 56, 204),
                primary: C::from_rgb(108, 56, 204),
                warn: C::from_rgb(159, 63, 45),
            }
        }
    }
    pub fn ui(ui: &Ui) -> Self {
        Self::of(ui.visuals().dark_mode)
    }
}
pub fn install(ctx: &Context) {
    for theme in [Theme::Light, Theme::Dark] {
        let mut style = theme.default_style();
        let p = Palette::of(theme == Theme::Dark);
        let v = &mut style.visuals;
        v.override_text_color = Some(p.fg);
        v.panel_fill = p.bg;
        v.window_fill = p.card;
        v.extreme_bg_color = p.bg;
        v.faint_bg_color = p.side;
        v.code_bg_color = p.side;
        v.window_stroke = Stroke::new(1.0_f32, p.line);
        v.window_corner_radius = 16.into();
        v.menu_corner_radius = 14.into();
        v.popup_shadow = Shadow {
            offset: [0, 5],
            blur: 20,
            spread: 0,
            color: Color32::from_black_alpha(if v.dark_mode { 90 } else { 26 }),
        };
        v.selection.bg_fill = p.selected;
        v.selection.stroke = Stroke::new(1.0_f32, p.accent);
        v.text_cursor.stroke = Stroke::new(1.5_f32, p.accent);
        v.warn_fg_color = p.warn;
        v.error_fg_color = p.warn;
        v.hyperlink_color = p.accent;
        let w = &mut v.widgets;
        for (widget, color) in [
            (&mut w.noninteractive, p.side),
            (&mut w.inactive, p.hover),
            (&mut w.hovered, p.hover),
            (&mut w.active, p.selected),
            (&mut w.open, p.selected),
        ] {
            widget.bg_fill = color;
            widget.weak_bg_fill = color;
            widget.bg_stroke = Stroke::NONE;
            widget.fg_stroke = Stroke::new(1.2_f32, p.fg);
            widget.corner_radius = 8.into();
            widget.expansion = 0.;
        }
        w.noninteractive.bg_stroke = Stroke::new(1.0_f32, p.line);
        style.spacing.item_spacing = vec2(7., 6.);
        style.spacing.button_padding = vec2(10., 6.);
        style.spacing.menu_margin = Margin::same(6);
        style
            .text_styles
            .insert(TextStyle::Body, FontId::proportional(15.));
        style
            .text_styles
            .insert(TextStyle::Button, FontId::proportional(14.));
        ctx.set_style_of(theme, style);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn last_settings_survive_close_while_writing() {
        let ctx = Context::default();
        let root = std::env::temp_dir().join(uuid::Uuid::new_v4().to_string());
        std::fs::create_dir_all(&root).unwrap();
        let mut desk = crate::Desk::new(&ctx, root.clone(), crate::Index::default());
        desk.font = Typeface::Serif;
        desk.persist(Some(&ctx));
        assert!(desk.writing.is_some());
        desk.font = Typeface::Mono;
        desk.mute_notifications = true;
        desk.appearance = Appearance::Light;
        desk.persist(Some(&ctx));
        desk.save();
        drop(desk);
        let file = root.join("profiles.json");
        let restored = crate::Desk::new(
            &ctx,
            root.clone(),
            serde_json::from_slice(&std::fs::read(&file).unwrap()).unwrap(),
        );
        assert_eq!(restored.font, Typeface::Mono);
        assert!(restored.mute_notifications);
        assert!(restored.appearance == Appearance::Light);
        std::fs::remove_file(file).unwrap();
        std::fs::remove_dir(root).unwrap();
    }
    #[test]
    fn theme_switch_system_and_persistence() {
        let ctx = Context::default();
        let root = std::env::temp_dir().join(uuid::Uuid::new_v4().to_string());
        std::fs::create_dir_all(&root).unwrap();
        let old = serde_json::from_str(r#"{"profiles":[],"active":null}"#).unwrap();
        let mut desk = crate::Desk::new(&ctx, root.clone(), old);
        assert!(desk.appearance == Appearance::System);
        for (choice, system, want) in [
            (Appearance::Dark, Theme::Light, Theme::Dark),
            (Appearance::Light, Theme::Dark, Theme::Light),
            (Appearance::System, Theme::Dark, Theme::Dark),
            (Appearance::System, Theme::Light, Theme::Light),
        ] {
            desk.appearance = choice;
            desk.appearance.apply(&ctx);
            let _ = ctx.run(
                RawInput {
                    system_theme: Some(system),
                    ..Default::default()
                },
                |ctx| {
                    assert_eq!(ctx.theme(), want);
                    assert_eq!(
                        ctx.style().visuals.panel_fill,
                        Palette::of(want == Theme::Dark).bg
                    );
                },
            );
            desk.save();
            let index: crate::Index =
                serde_json::from_slice(&std::fs::read(root.join("profiles.json")).unwrap())
                    .unwrap();
            assert!(index.appearance == choice);
        }
        std::fs::remove_file(root.join("profiles.json")).unwrap();
        std::fs::remove_dir(root).unwrap();
    }
}
