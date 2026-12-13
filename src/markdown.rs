//! Native rich text. No web view, HTML execution or automatic network fetches.
use crate::theme::Palette;
use eframe::egui::{
    cache::{ComputerMut, FrameCache},
    text::LayoutJob,
    *,
};
use pulldown_cmark::{Alignment, CodeBlockKind, Event, Options, Parser, Tag};
use std::sync::{Arc, OnceLock};
use twemoji_assets::png::PngTwemojiAsset;
use unicode_segmentation::UnicodeSegmentation;

enum Node {
    Group(Tag<'static>, Vec<Node>),
    Leaf(Event<'static>),
}
#[derive(Default)]
struct Markdown;
type Document = Arc<Vec<Node>>;
impl ComputerMut<(&str, bool), Document> for Markdown {
    fn compute(&mut self, (text, partial): (&str, bool)) -> Document {
        let mut input = text.to_owned();
        if partial {
            finish_line(&mut input);
        }
        let mut root = Vec::new();
        let mut stack: Vec<(Tag<'static>, Vec<Node>)> = Vec::new();
        let options = Options::ENABLE_TABLES
            | Options::ENABLE_STRIKETHROUGH
            | Options::ENABLE_TASKLISTS
            | Options::ENABLE_FOOTNOTES
            | Options::ENABLE_GFM;
        for event in Parser::new_ext(&input, options) {
            let item = match event {
                Event::Start(tag) => {
                    if stack.len() >= 48 {
                        return Arc::new(vec![Node::Leaf(Event::Text(input.clone().into()))]);
                    }
                    stack.push((tag.into_static(), vec![]));
                    continue;
                }
                Event::End(_) => {
                    let Some((tag, body)) = stack.pop() else {
                        continue;
                    };
                    Node::Group(tag, body)
                }
                e => Node::Leaf(e.into_static()),
            };
            if let Some((_, body)) = stack.last_mut() {
                body.push(item)
            } else {
                root.push(item)
            }
        }
        Arc::new(root)
    }
}

// Balance an unfinished final line for display only. Never edit the original message.
fn finish_line(s: &mut String) {
    let mut fence: Option<(char, usize)> = None;
    for line in s.lines() {
        let line = line.trim_start();
        let Some(ch @ ('~' | '`')) = line.chars().next() else {
            continue;
        };
        let n = line.chars().take_while(|c| *c == ch).count();
        if n < 3 {
            continue;
        }
        match fence {
            None => fence = Some((ch, n)),
            Some((c, m)) if c == ch && n >= m && line[n..].trim().is_empty() => fence = None,
            _ => {}
        }
    }
    if fence.is_some() {
        return;
    }
    let start = s.rfind('\n').map_or(0, |i| i + 1);
    let line = &s[start..];
    if line.starts_with("    ") {
        return;
    }
    if line
        .trim()
        .chars()
        .all(|c| matches!(c, '#' | '*' | '`' | '~' | '_'))
    {
        s.truncate(start);
        return;
    }
    let mut stack: Vec<&str> = vec![];
    let mut i = 0;
    while i < line.len() {
        let rest = &line[i..];
        let c = rest.chars().next().unwrap();
        if c == '\\' {
            i += 1 + rest[1..].chars().next().map_or(0, char::len_utf8);
            continue;
        }
        if !matches!(c, '*' | '_' | '~' | '`') {
            i += c.len_utf8();
            continue;
        }
        let n = rest.chars().take_while(|v| *v == c).count();
        let token = &rest[..n];
        let before = &line[..i];
        i += n;
        if i == line.len()
            && stack
                .last()
                .is_some_and(|open| open.len() > n && open.starts_with(token))
        {
            let missing = stack.last().unwrap()[n..].to_string();
            s.push_str(&missing);
            return;
        }
        if stack.last() == Some(&token) {
            stack.pop();
            continue;
        }
        if stack.last().is_some_and(|v| v.starts_with('`')) || n > 3 || (c == '~' && n == 1) {
            continue;
        }
        if c != '`' && before.ends_with(char::is_alphanumeric) {
            continue;
        }
        if !line[i..].starts_with(char::is_whitespace) && stack.len() < 12 {
            stack.push(token);
        }
    }
    let mut end = s.len();
    let mut suffix = String::new();
    for token in stack.into_iter().rev() {
        if end >= token.len() && s[..end].ends_with(token) {
            end -= token.len()
        } else {
            suffix.push_str(token)
        }
    }
    if !suffix.is_empty() {
        end = s[..end].trim_end().len();
    }
    s.truncate(end);
    s.push_str(&suffix);
}
fn url_for(s: &str) -> Option<&str> {
    let u = url::Url::parse(s).ok()?;
    (matches!(u.scheme(), "http" | "https")
        && u.host().is_some()
        && u.username().is_empty()
        && u.password().is_none())
    .then_some(s)
}
fn emoji(s: &str) -> Option<&'static PngTwemojiAsset> {
    if s.is_ascii() || s.contains('\u{fe0e}') {
        return None;
    }
    let c = s.chars().next()?;
    if c < '\u{2000}' && !s.contains('\u{fe0f}') {
        return None;
    }
    PngTwemojiAsset::from_emoji(s).or_else(|| {
        if s.contains('\u{fe0f}') {
            PngTwemojiAsset::from_emoji(&s.replace('\u{fe0f}', ""))
        } else {
            None
        }
    })
}
fn paint_emoji(ui: &Ui, asset: &'static PngTwemojiAsset, area: Rect) {
    if !ui.is_rect_visible(area) {
        return;
    }
    let bytes: &[u8] = asset;
    let key = Id::new(("twemoji", bytes.as_ptr() as usize));
    let old = ui.data(|d| d.get_temp::<TextureHandle>(key));
    let texture = if let Some(t) = old {
        t
    } else {
        let Ok(img) = ::image::load_from_memory_with_format(bytes, ::image::ImageFormat::Png)
        else {
            return;
        };
        let pixels = img.into_rgba8();
        let image = ColorImage::from_rgba_unmultiplied(
            [pixels.width() as usize, pixels.height() as usize],
            pixels.as_raw(),
        );
        let t = ui
            .ctx()
            .load_texture("emoji", image, TextureOptions::LINEAR);
        ui.data_mut(|d| d.insert_temp(key, t.clone()));
        t
    };
    ui.painter().image(
        texture.id(),
        area,
        Rect::from_min_max(Pos2::ZERO, pos2(1., 1.)),
        Color32::WHITE,
    );
}

#[derive(Clone, Copy)]
struct Style<'a> {
    size: f32,
    strong: bool,
    italic: bool,
    strike: bool,
    code: bool,
    hide_emoji: bool,
    link: Option<&'a str>,
    ink: Color32,
}
impl Style<'_> {
    fn body(p: Palette) -> Self {
        Self {
            size: 16.,
            strong: false,
            italic: false,
            strike: false,
            code: false,
            hide_emoji: false,
            link: None,
            ink: p.fg,
        }
    }
    fn response(ui: &Ui, p: Palette) -> Self {
        Self {
            hide_emoji: ui
                .data(|d| d.get_temp::<bool>(Id::new("no-emoji")))
                .unwrap_or_default(),
            ..Self::body(p)
        }
    }
    fn format(self, p: Palette) -> TextFormat {
        let font_id = if self.code {
            FontId::monospace(self.size * 0.91)
        } else if self.strong {
            FontId::new(self.size, FontFamily::Name("bold".into()))
        } else {
            FontId::proportional(self.size)
        };
        let color = if self.link.is_some() || self.code {
            p.accent
        } else {
            self.ink
        };
        TextFormat {
            font_id,
            color,
            italics: self.italic,
            line_height: (!self.code).then_some((self.size * 1.48).round()),
            valign: if self.code { Align::Max } else { Align::Center },
            background: if self.code {
                p.selected.gamma_multiply(0.65)
            } else {
                Color32::TRANSPARENT
            },
            underline: if self.link.is_some() {
                Stroke::new(1_f32, color.gamma_multiply(0.65))
            } else {
                Stroke::NONE
            },
            strikethrough: if self.strike {
                Stroke::new(1_f32, color)
            } else {
                Stroke::NONE
            },
            ..Default::default()
        }
    }
}
#[derive(Default)]
struct Inline {
    job: LayoutJob,
    icons: Vec<(usize, &'static PngTwemojiAsset, f32)>,
    links: Vec<(std::ops::Range<usize>, String)>,
}
impl Inline {
    fn append(&mut self, text: &str, style: Style<'_>, p: Palette) {
        if text.is_empty() {
            return;
        }
        let start = self.job.sections.len();
        let format = style.format(p);
        let mut last = 0;
        if !text.is_ascii() && !style.code {
            for (i, g) in text.grapheme_indices(true) {
                if let Some(asset) = emoji(g) {
                    if i > last {
                        self.job.append(&text[last..i], 0., format.clone());
                    }
                    if style.hide_emoji {
                        let alternative = match g.trim_end_matches('\u{fe0f}') {
                            "✅" | "☑" | "✔" => "[x]",
                            "❌" | "✖" => "[нет]",
                            "⚠" => "[!]",
                            "❓" => "?",
                            "❗" => "!",
                            _ => "",
                        };
                        if !alternative.is_empty() {
                            self.job.append(alternative, 0., format.clone());
                        } else if !self.job.text.is_empty()
                            && !self.job.text.ends_with(char::is_whitespace)
                            && text[i + g.len()..].starts_with(char::is_alphanumeric)
                        {
                            self.job.append(" ", 0., format.clone());
                        }
                        last = i + g.len();
                        if self.job.text.is_empty() || self.job.text.ends_with(' ') {
                            last += text[last..].chars().take_while(|c| *c == ' ').count();
                        }
                        continue;
                    }
                    let side = style.size * 1.13;
                    self.icons.push((self.job.sections.len(), asset, side));
                    // One em space reserves a single unbreakable cell, even for a ZWJ family.
                    let spacer = TextFormat {
                        color: Color32::TRANSPARENT,
                        font_id: FontId::proportional(side + 2.),
                        line_height: format.line_height,
                        ..Default::default()
                    };
                    self.job.append("\u{2003}", 0., spacer);
                    last = i + g.len();
                }
            }
        }
        if last < text.len() {
            self.job.append(&text[last..], 0., format)
        }
        if let Some(url) = style.link {
            self.links
                .push((start..self.job.sections.len(), url.to_owned()));
        }
    }
    fn add<'a>(&mut self, node: &'a Node, mut style: Style<'a>, p: Palette) {
        match node {
            Node::Group(tag, nodes) => {
                match tag {
                    Tag::Strong => style.strong = true,
                    Tag::Emphasis => style.italic = true,
                    Tag::Strikethrough => style.strike = true,
                    Tag::Link { dest_url, .. } | Tag::Image { dest_url, .. } => {
                        style.link = url_for(dest_url);
                        if matches!(tag, Tag::Image { .. }) {
                            self.append("🖼️ Изображение ", style, p);
                        }
                    }
                    _ => {}
                }
                for n in nodes {
                    self.add(n, style, p)
                }
            }
            Node::Leaf(event) => match event {
                Event::Text(text) => self.append(text, style, p),
                Event::Code(code) => {
                    style.code = true;
                    self.append(code, style, p);
                }
                Event::InlineHtml(s) | Event::Html(s)
                    if matches!(s.trim(), "<br>" | "<br/>" | "<br />") =>
                {
                    self.append("\n", style, p)
                }
                Event::InlineHtml(s) | Event::Html(s) => self.append(s, style, p),
                Event::HardBreak | Event::SoftBreak => self.append("\n", style, p),
                Event::TaskListMarker(ok) => self.append(
                    match (*ok, style.hide_emoji) {
                        (true, true) => "[x]  ",
                        (false, true) => "[ ]  ",
                        (true, false) => "✅  ",
                        (false, false) => "⚪  ",
                    },
                    style,
                    p,
                ),
                Event::FootnoteReference(n) => {
                    style.ink = p.accent;
                    self.append(&format!("[{n}]"), style, p);
                }
                _ => {}
            },
        }
    }
    fn show(mut self, ui: &mut Ui) {
        if self.job.text.is_empty() {
            return;
        }
        self.job.wrap.max_width = ui.available_width().max(26.);
        let galley = ui.fonts(|f| f.layout_job(self.job));
        let response = crate::selection::label(ui, Label::new(galley.clone()));
        if !ui.is_rect_visible(response.rect) || (self.links.is_empty() && self.icons.is_empty()) {
            return;
        }
        let origin = response.rect.min.to_vec2();
        let mut icons = self.icons.iter().peekable();
        let mut links = self.links.iter().peekable();
        for (r, row) in galley.rows.iter().enumerate() {
            let mut active: Option<(&str, Rect)> = None;
            for glyph in &row.glyphs {
                let idx = glyph.section_index as usize;
                if let Some((_, asset, side)) = icons.next_if(|(index, _, _)| *index == idx) {
                    let center =
                        pos2(glyph.pos.x + glyph.advance_width * 0.5, row.rect.center().y) + origin;
                    paint_emoji(
                        ui,
                        asset,
                        Rect::from_center_size(center, Vec2::splat(*side)),
                    );
                }
                while links.peek().is_some_and(|(range, _)| idx >= range.end) {
                    links.next();
                }
                let url = links
                    .peek()
                    .filter(|(range, _)| range.contains(&idx))
                    .map(|(_, url)| url.as_str());
                if active.as_ref().map(|(v, _)| *v) != url {
                    if let Some((target, rect)) = active.take() {
                        link(ui, response.id.with(r), target, rect);
                    }
                }
                if let Some(target) = url {
                    let area = glyph.logical_rect().translate(origin);
                    let (_, rect) = active.get_or_insert((target, area));
                    *rect = rect.union(area);
                }
            }
            if let Some((target, rect)) = active {
                link(ui, response.id.with(r), target, rect)
            }
        }
    }
}
fn link(ui: &mut Ui, id: Id, target: &str, rect: Rect) {
    let click = ui
        .interact(rect, id.with(rect.min.x.to_bits()), Sense::click())
        .on_hover_cursor(CursorIcon::PointingHand)
        .on_hover_text(target);
    if click.clicked() {
        ui.ctx().open_url(OpenUrl::new_tab(target));
    }
}
pub fn plain(ui: &mut Ui, text: &str) {
    let p = Palette::ui(ui);
    let mut line = Inline::default();
    line.append(text, Style::body(p), p);
    line.show(ui);
}

#[derive(Default)]
struct Highlighter;
impl ComputerMut<(&str, &str, bool), Arc<LayoutJob>> for Highlighter {
    fn compute(&mut self, (language, code, dark): (&str, &str, bool)) -> Arc<LayoutJob> {
        use syntect::{easy::HighlightLines, highlighting::ThemeSet, parsing::SyntaxSet};
        static SYNTAX: OnceLock<SyntaxSet> = OnceLock::new();
        static THEMES: OnceLock<ThemeSet> = OnceLock::new();
        let sys = SYNTAX.get_or_init(SyntaxSet::load_defaults_newlines);
        let themes = THEMES.get_or_init(ThemeSet::load_defaults);
        let color = Palette::of(dark).fg;
        let mut job = LayoutJob::default();
        let font = FontId::monospace(14.);
        let token = match language {
            "ts" | "typescript" | "tsx" | "jsx" => "js",
            "powershell" | "shell" | "bash" => "sh",
            "csharp" => "cs",
            "rust" => "rs",
            "python" => "py",
            x => x,
        };
        let syntax = sys.find_syntax_by_token(token);
        let theme = themes.themes.get(if dark {
            "base16-ocean.dark"
        } else {
            "InspiredGitHub"
        });
        let mut highlighter = syntax.zip(theme).map(|(s, t)| HighlightLines::new(s, t));
        for line in code.split_inclusive('\n') {
            if let Some(h) = highlighter
                .as_mut()
                .filter(|_| line.len() < 4096 && code.len() < 128 * 1024)
            {
                if let Ok(parts) = h.highlight_line(line, sys) {
                    for (style, part) in parts {
                        let c = style.foreground;
                        let mut ink = Color32::from_rgb(c.r, c.g, c.b);
                        if dark && c.r.max(c.g).max(c.b) < 155 {
                            ink = Palette::of(true).dim;
                        }
                        job.append(
                            part,
                            0.,
                            TextFormat {
                                font_id: font.clone(),
                                color: ink,
                                line_height: Some(20.),
                                ..Default::default()
                            },
                        );
                    }
                    continue;
                }
            }
            job.append(
                line,
                0.,
                TextFormat {
                    font_id: font.clone(),
                    color,
                    line_height: Some(20.),
                    ..Default::default()
                },
            );
        }
        Arc::new(job)
    }
}
fn code_block(ui: &mut Ui, kind: &CodeBlockKind<'_>, children: &[Node], streaming: bool) {
    let p = Palette::ui(ui);
    let lang = match kind {
        CodeBlockKind::Fenced(info) => info.split_whitespace().next().unwrap_or(""),
        _ => "",
    };
    let code: String = children
        .iter()
        .filter_map(|n| match n {
            Node::Leaf(Event::Text(v)) => Some(v.as_ref()),
            _ => None,
        })
        .collect();
    let shown = code.strip_suffix('\n').unwrap_or(&code);
    let dark = ui.visuals().dark_mode;
    let id = ui.id().with("fold-code");
    let mut fold = collapsing_header::CollapsingState::load_with_default_open(ui.ctx(), id, true);
    Frame::new()
        .fill(p.side)
        .stroke(Stroke::new(1_f32, p.line))
        .inner_margin(10)
        .corner_radius(10)
        .show(ui, |ui| {
            ui.set_width(ui.available_width());
            ui.horizontal(|ui| {
                let title = if lang.is_empty() { "Код" } else { lang };
                let arrow = if fold.is_open() { "▾" } else { "▸" };
                if ui
                    .add(
                        Button::new(
                            RichText::new(format!(
                                "{arrow}  {}",
                                title.chars().take(24).collect::<String>()
                            ))
                            .color(p.dim)
                            .size(13.),
                        )
                        .frame(false),
                    )
                    .clicked()
                {
                    fold.toggle(ui);
                }
                ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                    if ui
                        .add(
                            Button::new(RichText::new("Копировать код").color(p.accent).size(13.))
                                .frame(false),
                        )
                        .clicked()
                    {
                        ui.ctx().copy_text(code.clone());
                    }
                });
            });
            fold.show_body_unindented(ui, |ui| {
                if shown.is_empty() {
                    return;
                }
                ui.separator();
                ScrollArea::horizontal()
                    .id_salt("source")
                    .auto_shrink([false, true])
                    .show(ui, |ui| {
                        if lang.is_empty() || streaming {
                            crate::selection::label(
                                ui,
                                Label::new(
                                    RichText::new(shown)
                                        .font(FontId::monospace(14.))
                                        .color(p.fg),
                                )
                                .extend(),
                            );
                        } else {
                            let job = ui.ctx().memory_mut(|mem| {
                                mem.caches
                                    .cache::<FrameCache<Arc<LayoutJob>, Highlighter>>()
                                    .get((lang, shown, dark))
                            });
                            crate::selection::label(ui, Label::new((*job).clone()).extend());
                        }
                    });
            });
        });
}
fn table(ui: &mut Ui, align: &[Alignment], rows: &[Node]) {
    let p = Palette::ui(ui);
    let count = align.len().max(1);
    let cell = ((ui.available_width() - 2.) / count as f32).max(125.);
    ScrollArea::horizontal()
        .id_salt("table")
        .auto_shrink([false, true])
        .show(ui, |ui| {
            ui.spacing_mut().item_spacing = Vec2::ZERO;
            for (r, row) in rows.iter().enumerate() {
                let Node::Group(kind, cells) = row else {
                    continue;
                };
                let header = matches!(kind, Tag::TableHead);
                let fill = if header {
                    p.selected
                } else if r % 2 == 0 {
                    p.side
                } else {
                    p.bg
                };
                let start = ui.next_widget_position();
                let bg = ui.painter().add(Shape::Noop);
                let row = ui.horizontal_top(|ui| {
                    for (i, c) in cells.iter().enumerate() {
                        let Node::Group(Tag::TableCell, body) = c else {
                            continue;
                        };
                        let a = match align.get(i) {
                            Some(Alignment::Right) => Align::Max,
                            Some(Alignment::Center) => Align::Center,
                            _ => Align::Min,
                        };
                        ui.allocate_ui_with_layout(
                            vec2(cell, 35.),
                            Layout::top_down(Align::Min),
                            |ui| {
                                ui.set_width(cell);
                                ui.set_min_height(35.);
                                ui.add_space(6.);
                                ui.scope_builder(
                                    UiBuilder::new().layout(Layout::top_down(a)).max_rect(
                                        ui.available_rect_before_wrap().shrink2(vec2(10., 0.)),
                                    ),
                                    |ui| {
                                        let mut line = Inline::default();
                                        let mut style = Style::response(ui, p);
                                        style.size = 15.;
                                        style.strong = header;
                                        for n in body {
                                            line.add(n, style, p);
                                        }
                                        line.show(ui);
                                    },
                                );
                                ui.add_space(6.);
                            },
                        );
                    }
                });
                let area = Rect::from_min_size(
                    start,
                    vec2(cell * count as f32, row.response.rect.height()),
                );
                ui.painter().set(
                    bg,
                    Shape::rect_filled(
                        area,
                        if header {
                            CornerRadius {
                                nw: 7,
                                ne: 7,
                                sw: 0,
                                se: 0,
                            }
                        } else {
                            CornerRadius::ZERO
                        },
                        fill,
                    ),
                );
                ui.painter()
                    .hline(area.x_range(), area.bottom(), Stroke::new(1_f32, p.line));
            }
        });
}
fn flush(ui: &mut Ui, line: &mut Inline) {
    if !line.job.text.is_empty() {
        std::mem::take(line).show(ui);
    }
}
fn blocks(ui: &mut Ui, nodes: &[Node], streaming: bool) {
    let p = Palette::ui(ui);
    let normal = Style::response(ui, p);
    let mut line = Inline::default();
    for (i, node) in nodes.iter().enumerate() {
        let tail = streaming && i + 1 == nodes.len();
        match node {
            Node::Leaf(Event::Rule) => {
                flush(ui, &mut line);
                ui.separator();
            }
            Node::Group(tag, children)
                if !matches!(
                    tag,
                    Tag::Strong
                        | Tag::Strikethrough
                        | Tag::Emphasis
                        | Tag::Link { .. }
                        | Tag::Image { .. }
                ) =>
            {
                flush(ui, &mut line);
                ui.push_id(i,|ui| match tag {
                    Tag::Heading{..} | Tag::Paragraph => {
                        let mut style=normal;
                        if let Tag::Heading{level,..}=tag {
                            style.size=match *level as u8{1=>25.,2=>22.,3=>19.,_=>17.};
                            style.strong=true;
                            if i>0 {ui.add_space(6.);}
                        }
                        let mut paragraph=Inline::default();
                        for n in children {paragraph.add(n,style,p);}
                        paragraph.show(ui);
                    }
                    Tag::BlockQuote(_)=>{
                        let response=Frame::new().inner_margin(Margin::symmetric(14,8)).corner_radius(6).fill(p.side).show(ui,|ui|{
                            ui.set_width(ui.available_width());blocks(ui,children,tail)
                        }).response;
                        let rect=response.rect;
                        ui.painter().rect_filled(Rect::from_min_size(rect.min,vec2(3.,rect.height())),2,p.accent);
                    }
                    Tag::List(start)=>{
                        for (n,item) in children.iter().enumerate(){
                            let Node::Group(Tag::Item,parts)=item else {continue};
                            let task=matches!(parts.first(),Some(Node::Leaf(Event::TaskListMarker(_)))) ||
                              matches!(parts.first(),Some(Node::Group(Tag::Paragraph,inside)) if matches!(inside.first(),Some(Node::Leaf(Event::TaskListMarker(_)))));
                            let marker=start.map_or_else(||"•".to_string(),|k|format!("{}.",k.saturating_add(n as u64)));
                            let indent=if task{0.}else if start.is_some(){(marker.len() as f32*9.+7.).max(26.)}else{19.};
                            let point=ui.next_widget_position();
                            if !task{
                                ui.painter().text(point+vec2(indent-7.,11.),Align2::RIGHT_CENTER,marker,FontId::proportional(16.),p.accent);
                            }
                            ui.push_id(n,|ui|{
                                Frame::new().inner_margin(Margin{left:indent as i8,..Default::default()}).show(ui,|ui|{
                                    blocks(ui,parts,tail && n+1==children.len());
                                });
                            });
                        }
                    }
                    Tag::CodeBlock(kind)=>code_block(ui,kind,children,tail),
                    Tag::Table(align)=>table(ui,align,children),
                    Tag::FootnoteDefinition(name)=>{
                        ui.label(RichText::new(format!("[{name}]")).color(p.accent).small());
                        blocks(ui,children,tail);
                    }
                    _=>blocks(ui,children,tail)
                });
            }
            _ => line.add(node, normal, p),
        }
    }
    flush(ui, &mut line);
}
pub fn show(ui: &mut Ui, source: &str, streaming: bool) {
    let document = ui.ctx().memory_mut(|mem| {
        mem.caches
            .cache::<FrameCache<Document, Markdown>>()
            .get((source, streaming))
    });
    ui.scope(|ui| {
        if streaming {
            let key = ui.id().with("text-appeared");
            let now = ui.input(|i| i.time);
            let start = ui.data_mut(|d| *d.get_temp_mut_or_insert_with::<f64>(key, || now));
            let amount = ((now - start) / 0.12).clamp(0., 1.) as f32;
            if amount < 1. {
                ui.set_opacity(0.58 + 0.42 * amount);
                ui.ctx().request_repaint();
            }
        }
        ui.spacing_mut().item_spacing.y = 5.;
        blocks(ui, &document, streaming);
    });
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn russian_headings_and_inline_styles() {
        let parsed = Markdown.compute((
            "## Урок\n\n**Не подглядывай** и *попробуй* `x` ~~сам~~.",
            false,
        ));
        assert!(matches!(parsed[0], Node::Group(Tag::Heading { .. }, _)));
        let Node::Group(Tag::Paragraph, parts) = &parsed[1] else {
            panic!("paragraph")
        };
        let p = Palette::of(true);
        let mut line = Inline::default();
        for n in parts {
            line.add(n, Style::body(p), p)
        }
        assert_eq!(line.job.text, "Не подглядывай и попробуй x сам.");
        let sections = &line.job.sections;
        assert!(sections
            .iter()
            .any(|s| s.format.font_id.family == FontFamily::Name("bold".into())));
        assert!(sections.iter().any(|s| s.format.italics));
        assert!(sections
            .iter()
            .any(|s| s.format.font_id.family == FontFamily::Monospace));
        assert!(sections
            .iter()
            .any(|s| s.format.strikethrough != Stroke::NONE));
    }
    #[test]
    fn streaming_balances_inline_delimiters_without_changing_code() {
        for (src, want) in [
            ("##", ""),
            ("**Текст", "**Текст**"),
            ("**Текст*", "**Текст**"),
            ("Текст с `кодом", "Текст с `кодом`"),
            ("```rust\n**a", "```rust\n**a"),
            ("2 * 3", "2 * 3"),
            ("a_b", "a_b"),
        ] {
            let mut input = src.to_owned();
            finish_line(&mut input);
            assert_eq!(input, want);
        }
    }
    #[test]
    fn no_emoji_preserves_words_and_literal_code() {
        let p = Palette::of(true);
        let mut style = Style::body(p);
        style.hide_emoji = true;
        let mut line = Inline::default();
        line.append("🧑🏽‍💻  Текст🔥слово ✅", style, p);
        assert!(line.icons.is_empty());
        assert_eq!(line.job.text, "Текст слово [x]");
        style.code = true;
        line.append(" 🚀", style, p);
        assert!(line.job.text.ends_with(" 🚀"));
    }
    #[test]
    fn glyphs_emoji_and_links() {
        let mut line = Inline::default();
        let p = Palette::of(false);
        line.append("🔥 👩‍💻 🇷🇺 🧑🏽‍💻 ✅ ❤️", Style::body(p), p);
        assert_eq!(line.icons.len(), 6);
        for (_, asset, _) in line.icons {
            let bytes: &[u8] = asset;
            assert!(bytes.starts_with(b"\x89PNG"));
        }
        assert!(url_for("https://example.org").is_some());
        for link in [
            "file:///C:/test",
            "javascript:alert(1)",
            "data:text/plain,x",
            "https://name@example.org/",
        ] {
            assert!(url_for(link).is_none());
        }
    }
    #[test]
    fn tables_code_and_lists_fit_a_narrow_viewport() {
        let ctx = Context::default();
        crate::ui::setup(&ctx, Default::default());
        let src="# Пример 💡\n\n> Цитата\n\n1. Один\n2. Два\n    - [x] Этап\n\n| A | B | C |\n|:-|:-:|-:|\n|один|два|три|\n\n```rust\nfn main(){println!(\"**a**\");}\n```\n\n[сайт](https://example.org/)";
        for theme in [Theme::Light, Theme::Dark] {
            ctx.set_theme(theme);
            let out = ctx.run(
                RawInput {
                    screen_rect: Some(Rect::from_min_size(Pos2::ZERO, vec2(350., 870.))),
                    ..Default::default()
                },
                |ctx| {
                    CentralPanel::default().show(ctx, |ui| {
                        let width = ui.available_width();
                        show(ui, src, false);
                        assert!(ui.min_rect().width() <= width + 1.);
                    });
                },
            );
            assert!(!out.shapes.is_empty());
        }
        let job = Highlighter.compute(("rust", "fn main() {}", true));
        assert_eq!(job.text, "fn main() {}");
        assert!(job.sections.len() > 1);
    }
}
