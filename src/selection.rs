use eframe::egui::{
    text::CCursor,
    text_selection::{
        visuals::paint_text_selection, CCursorRange, CursorRange, LabelSelectionState,
    },
    *,
};
use unicode_segmentation::UnicodeSegmentation;

fn clicked_word(response: &Response, galley: &Galley, pos: Pos2) -> Option<CCursorRange> {
    if !response.double_clicked() {
        return None;
    }
    let index = galley
        .cursor_from_pos(response.interact_pointer_pos()? - pos)
        .ccursor
        .index;
    let text = galley.text();
    let byte = text
        .char_indices()
        .nth(index)
        .map_or(text.len(), |(i, _)| i);
    let (start, word) = text
        .unicode_word_indices()
        .find(|(i, w)| *i <= byte && byte <= *i + w.len())?;
    let lo = text[..start].chars().count();
    Some(CCursorRange::two(
        CCursor::new(lo),
        CCursor::new(lo + word.chars().count()),
    ))
}

pub fn edit(ui: &mut Ui, edit: TextEdit<'_>) -> Response {
    let mut out = edit.show(ui);
    if let Some(range) = clicked_word(&out.response, &out.galley, out.galley_pos) {
        out.state.cursor.set_char_range(Some(range));
        out.state.store(ui.ctx(), out.response.id);
        ui.ctx().request_repaint();
    }
    out.response
}

// egui 0.31 keeps label selection private. Override double clicks only,
// leaving drag selection across labels and triple clicks to egui.
type Word = (Id, CCursorRange);
fn word_id() -> Id {
    Id::new("chat-selected-word")
}

pub fn begin(ctx: &Context) {
    if ctx.input(|i| {
        i.pointer.any_pressed()
            || !i.focused
            || i.key_pressed(Key::Escape)
            || (i.modifiers.command && i.key_pressed(Key::A))
    }) {
        ctx.data_mut(|d| d.remove::<Word>(word_id()));
    }
}

pub fn label(ui: &mut Ui, label: Label) -> Response {
    let (pos, mut galley, response) = label.selectable(true).layout_in_ui(ui);
    response.widget_info(|| WidgetInfo::labeled(WidgetType::Label, ui.is_enabled(), galley.text()));
    if !ui.is_rect_visible(response.rect) {
        return response;
    }
    if let Some(range) = clicked_word(&response, &galley, pos) {
        let mut native = LabelSelectionState::load(ui.ctx());
        native.clear_selection();
        native.store(ui.ctx());
        ui.data_mut(|d| d.insert_temp(word_id(), (response.id, range)));
    }
    let word = ui.data(|d| d.get_temp::<Word>(word_id()));
    let color = ui.visuals().text_color();
    if let Some((_, range)) = word.filter(|(id, _)| *id == response.id) {
        let range = CursorRange {
            primary: galley.from_ccursor(range.primary),
            secondary: galley.from_ccursor(range.secondary),
        };
        if ui.input(|i| {
            i.events
                .iter()
                .any(|e| matches!(e, Event::Copy | Event::Cut))
        }) {
            let chars = range.as_sorted_char_range();
            ui.ctx().copy_text(
                galley
                    .text()
                    .chars()
                    .skip(chars.start)
                    .take(chars.len())
                    .collect(),
            );
        }
        paint_text_selection(&mut galley, ui.visuals(), &range, None);
        ui.painter().galley(pos, galley, color);
    } else {
        LabelSelectionState::label_text_selection(ui, &response, pos, galley, color, Stroke::NONE);
    }
    response.on_hover_cursor(CursorIcon::Text)
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn double_click_copies_one_russian_word() {
        for editor in [false, true] {
            let ctx = Context::default();
            crate::ui::setup(&ctx, Default::default());
            let sample = "почему тут отображается ошибка как будто бы у нас все в ошибках";
            let mut draft = sample.to_owned();
            let mut frame = |events| {
                ctx.run(
                    RawInput {
                        events,
                        ..Default::default()
                    },
                    |ctx| {
                        begin(ctx);
                        CentralPanel::default().show(ctx, |ui| {
                            if editor {
                                edit(ui, TextEdit::multiline(&mut draft));
                            } else {
                                crate::markdown::plain(ui, sample);
                            }
                        });
                    },
                )
            };
            let out = frame(vec![]);
            let pos = out
                .shapes
                .iter()
                .find_map(|s| match &s.shape {
                    Shape::Text(txt) if txt.galley.text() == sample => Some(
                        txt.pos
                            + txt
                                .galley
                                .pos_from_ccursor(CCursor::new(15))
                                .center()
                                .to_vec2(),
                    ),
                    _ => None,
                })
                .unwrap();
            for pressed in [true, false, true, false] {
                frame(vec![
                    Event::PointerMoved(pos),
                    Event::PointerButton {
                        pos,
                        button: PointerButton::Primary,
                        pressed,
                        modifiers: Modifiers::NONE,
                    },
                ]);
            }
            let out = frame(vec![Event::Copy]);
            assert!(
                out.platform_output
                    .commands
                    .iter()
                    .any(|cmd| matches!(cmd,OutputCommand::CopyText(text) if text=="отображается")),
                "editor={editor}, {:?}",
                out.platform_output.commands
            );
        }
    }
}
