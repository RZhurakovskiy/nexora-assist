use serde::{Deserialize, Serialize};

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Study {
    #[default]
    Off,
    Socratic,
    Recall,
    Explain,
    Practice,
}
impl Study {
    pub const ALL: [Self; 5] = [
        Self::Off,
        Self::Socratic,
        Self::Recall,
        Self::Explain,
        Self::Practice,
    ];
    pub fn name(self) -> &'static str {
        match self {
            Self::Off => "Без обучения",
            Self::Socratic => "Сократовский диалог",
            Self::Recall => "Активное вспоминание",
            Self::Explain => "Метод Фейнмана",
            Self::Practice => "Практика по шагам",
        }
    }
    pub fn hint(self) -> &'static str {
        match self {
            Self::Off => "Обычные ответы на вопросы",
            Self::Socratic => "Наводящие вопросы и подсказки",
            Self::Recall => "Проверка знаний без подсказок",
            Self::Explain => "Попробуйте объяснить тему своими словами",
            Self::Practice => "От примера к самостоятельной задаче",
        }
    }
    pub fn is_instruction(text: &str) -> bool {
        text.starts_with("[Nexora Assist · ")
            && Self::ALL
                .iter()
                .any(|mode| mode.prompt().as_deref() == Some(text))
    }
    pub fn prompt(self) -> Option<String> {
        let method=match self{
        Self::Off=>return None,
        Self::Socratic=>"Ask one short guiding question about the learner's current reasoning. Wait for their answer. Use follow-up questions to test assumptions, give a small hint if stuck, and ask them to state their conclusion. Do not give the solution up front unless requested.",
        Self::Recall=>"Start with one retrieval question. Wait for an attempt before giving the answer. Give specific corrective feedback, revisit missed ideas later in the conversation, and end with a short recall check. Never claim to schedule reminders.",
        Self::Explain=>"Ask the learner to explain the concept to a beginner in their own words. Identify one gap, illustrate it with a concrete example and ask for a revised explanation. Wait for their response.",
        Self::Practice=>"Show one concise worked example, then give one related exercise with less guidance. Wait for an attempt, check it, and adapt difficulty. Reveal the solution if explicitly requested.",
    };
        Some(format!("[Nexora Assist · {}]\nTutor the learner in their language. Adapt to their current level. If a topic is missing ask for it. Apply this learning style only to this turn. {method}",self.name()))
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn study_opt_in() {
        assert!(Study::default().prompt().is_none());
        for mode in &Study::ALL[1..] {
            assert!(mode.prompt().unwrap().contains(mode.name()));
        }
    }
}
