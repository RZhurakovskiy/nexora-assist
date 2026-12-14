//! One visible turn at a time per profile. No reasoning contents are retained here.
use serde_json::{json, Value};
use std::time::{Duration, Instant};

#[derive(Default)]
pub struct Live {
    pub phase: &'static str,
    pub started: Option<Instant>,
    pub elapsed: Duration,
    pub jump: bool,
    pub fresh_message: Option<String>,
    pub failed: bool,
}
fn phase(kind: &str) -> &'static str {
    match kind {
        "agentMessage" => "Отвечаю…",
        "commandExecution" => "Выполняю команду…",
        "fileChange" => "Изменяю файлы…",
        "collabAgentToolCall" => "Работаю с помощниками…",
        "mcpToolCall" | "dynamicToolCall" => "Вызываю инструмент…",
        "webSearch" => "Ищу в интернете…",
        "plan" => "Составляю план…",
        "contextCompaction" => "Сжимаю контекст…",
        _ => "Думаю…",
    }
}
fn trim_output(s: &mut String) {
    const CAP: usize = 64 * 1024;
    if s.len() > CAP {
        let start = s.ceil_char_boundary(s.len() - CAP + 6);
        s.replace_range(..start, "…\n");
    }
}
pub fn memory_part(index: usize, part: &Value) -> bool {
    index > 0
        && part["text"].as_str().is_some_and(|text| {
            text.starts_with(crate::session::MEMORY_PREFIX)
                || text.starts_with(crate::session::ASSISTANT_PREFIX)
        })
}
// The session holds thumbnails separately. Keep encoded data out of the transcript.
fn display_content(content: &Value) -> Value {
    match content.as_array() {
        Some(parts) => Value::Array(
            parts
                .iter()
                .enumerate()
                .filter(|(i, part)| !memory_part(*i, part))
                .map(|(_, part)| match part["type"].as_str() {
                    Some("image" | "localImage") => json!({"type":"image"}),
                    _ => part.clone(),
                })
                .collect(),
        ),
        None => content.clone(),
    }
}
pub fn history_item(item: &Value) -> Option<Value> {
    match item["type"].as_str() {
        Some("reasoning") => None,
        Some("userMessage") => Some(
            json!({"type":"userMessage","id":item["id"],"content":display_content(&item["content"])}),
        ),
        _ => Some(item.clone()),
    }
}
fn entry<'a>(messages: &'a mut Vec<Value>, id: &Value, kind: &str) -> &'a mut Value {
    let idx = messages
        .iter()
        .rposition(|v| v["id"] == *id)
        .unwrap_or_else(|| {
            messages.push(json!({"type":kind,"id":id}));
            messages.len() - 1
        });
    &mut messages[idx]
}
impl Live {
    pub fn begin(&mut self) {
        *self = Self {
            started: Some(Instant::now()),
            phase: "Отправляю…",
            jump: true,
            ..Default::default()
        };
    }
    pub fn thinking(&mut self) {
        self.started.get_or_insert_with(Instant::now);
        self.phase = "Думаю…";
    }
    pub fn finish(&mut self, status: &str, messages: &mut [Value]) {
        self.elapsed = self.started.take().map(|t| t.elapsed()).unwrap_or_default();
        self.failed = status == "failed";
        self.phase = match status {
            "failed" => "Ошибка",
            "interrupted" => "Остановлено",
            "completed" => "Готово",
            _ => "Завершено",
        };
        for item in messages.iter_mut().filter(|v| v["live"] == true) {
            item["live"] = json!(false);
            if item["status"] == "inProgress" {
                item["status"] = json!(status);
            }
        }
    }
    pub fn update(&mut self, m: &str, p: &Value, messages: &mut Vec<Value>) {
        let id = &p["itemId"];
        match m {
            "item/started" | "item/completed" => {
                let item = &p["item"];
                let kind = item["type"].as_str().unwrap_or_default();
                let started = m == "item/started";
                self.phase = if started {
                    phase(kind)
                } else {
                    "Думаю…"
                };
                if kind == "reasoning" || !item["id"].is_string() {
                    return;
                }
                if !started && matches!(kind, "agentMessage" | "plan") {
                    self.fresh_message = item["id"].as_str().map(str::to_owned);
                }
                let old = entry(messages, &item["id"], kind);
                if let Some(fields) = item.as_object() {
                    for (key, value) in fields {
                        if matches!(key.as_str(), "text" | "aggregatedOutput" | "changes")
                            && (value.is_null()
                                || value == ""
                                || value.as_array().is_some_and(Vec::is_empty))
                            && !old[key].is_null()
                        {
                            continue;
                        }
                        old[key] = if kind == "userMessage" && key == "content" {
                            display_content(value)
                        } else {
                            value.clone()
                        };
                    }
                }
                old["live"] = json!(started);
                if let Some(Value::String(text)) = old.get_mut("aggregatedOutput") {
                    trim_output(text);
                }
            }
            "turn/plan/updated" => {
                let key = json!(format!("steps-{}", p["turnId"]));
                entry(messages, &key, "steps")["steps"] = p["plan"].clone();
            }
            "error" if p["willRetry"] == true => self.phase = "Повторяю запрос…",
            _ if !id.is_string() => {}
            "item/fileChange/patchUpdated" => {
                self.phase = phase("fileChange");
                let v = entry(messages, id, "fileChange");
                v["live"] = json!(true);
                v["changes"] = p["changes"].clone();
            }
            "item/mcpToolCall/progress" => {
                self.phase = phase("mcpToolCall");
                let v = entry(messages, id, "mcpToolCall");
                v["live"] = json!(true);
                v["progress"] = p["message"].clone();
            }
            "item/agentMessage/delta"
            | "item/plan/delta"
            | "item/commandExecution/outputDelta"
            | "item/fileChange/outputDelta" => {
                let (kind, key) = match m {
                    "item/agentMessage/delta" => ("agentMessage", "text"),
                    "item/plan/delta" => ("plan", "text"),
                    "item/fileChange/outputDelta" => ("fileChange", "aggregatedOutput"),
                    _ => ("commandExecution", "aggregatedOutput"),
                };
                self.phase = phase(kind);
                let v = entry(messages, id, kind);
                v["live"] = json!(true);
                if !v[key].is_string() {
                    v[key] = json!("");
                }
                if let Value::String(buf) = &mut v[key] {
                    buf.push_str(p["delta"].as_str().unwrap_or_default());
                    if key == "aggregatedOutput" {
                        trim_output(buf);
                    }
                }
            }
            _ => {}
        }
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn transcript_omits_raw_attachments_and_reasoning() {
        let item = json!({"id":"u","type":"userMessage","content":[
            {"type":"text","text":"картинка"},{"type":"image","url":"data:image/png;base64,abc"},{"type":"localImage","path":"C:/private.png"}
        ]});
        let shown = history_item(&item).unwrap();
        assert_eq!(shown["content"][0]["text"], "картинка");
        assert_eq!(shown["content"][1], json!({"type":"image"}));
        assert_eq!(shown["content"][2], json!({"type":"image"}));
        assert!(history_item(&json!({"type":"reasoning"})).is_none());
    }
    #[test]
    fn live_command_partial_complete_and_utf8() {
        let mut l = Live::default();
        l.begin();
        let mut m = Vec::new();
        l.update(
            "item/started",
            &json!({"item":{"type":"commandExecution","id":"a","command":"cargo test"}}),
            &mut m,
        );
        for delta in ["Привет ", "мир"] {
            l.update(
                "item/commandExecution/outputDelta",
                &json!({"itemId":"a","delta":delta}),
                &mut m,
            );
        }
        assert_eq!(l.phase, "Выполняю команду…");
        l.update("item/completed",&json!({"item":{"type":"commandExecution","id":"a","aggregatedOutput":null,"exitCode":0}}),&mut m);
        assert_eq!(m.len(), 1);
        assert_eq!(m[0]["aggregatedOutput"], "Привет мир");
        assert_eq!(m[0]["command"], "cargo test");
        let mut log = "тест🌎".repeat(9000);
        trim_output(&mut log);
        assert!(log.len() <= 65536 && log.ends_with('🌎'));
    }
    #[test]
    fn live_text_steps_tools_and_patch() {
        let mut l = Live::default();
        l.begin();
        let mut m = Vec::new();
        l.update(
            "item/started",
            &json!({"item":{"id":"r","type":"reasoning","content":["private"]}}),
            &mut m,
        );
        assert!(m.is_empty());
        for state in ["pending", "completed"] {
            l.update(
                "turn/plan/updated",
                &json!({"turnId":"t","plan":[{"step":"A","status":state}]}),
                &mut m,
            );
        }
        assert_eq!(m[0]["steps"][0]["status"], "completed");
        l.update(
            "item/fileChange/patchUpdated",
            &json!({"itemId":"f","changes":[{"path":"file"}]}),
            &mut m,
        );
        assert_eq!(m[1]["changes"][0]["path"], "file");
        l.update(
            "item/mcpToolCall/progress",
            &json!({"itemId":"t","message":"running"}),
            &mut m,
        );
        assert_eq!(m[2]["progress"], "running");
        for delta in ["a", "b"] {
            l.update(
                "item/agentMessage/delta",
                &json!({"itemId":"b","delta":delta}),
                &mut m,
            );
        }
        assert_eq!(m[3]["text"], "ab");
        l.update(
            "item/completed",
            &json!({"item":{"id":"b","type":"agentMessage","text":"abc"}}),
            &mut m,
        );
        assert_eq!(m.len(), 4);
        assert_eq!(m[3]["text"], "abc");
        l.finish("interrupted", &mut m);
        assert_eq!(l.phase, "Остановлено");
        assert_eq!(m[2]["live"], false);
    }
}
