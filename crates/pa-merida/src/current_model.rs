//! The session's current model, shown in the status bar.

use serde_json::Value;

/// The session's model and thinking level, from `get_state`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CurrentModel {
    pub provider: String,
    pub id: String,
    pub thinking: String,
}

impl CurrentModel {
    /// Read `model` and `thinkingLevel` from a `get_state` reply; `None`
    /// when the reply names no model.
    #[must_use]
    pub fn from_state(data: &Value) -> Option<Self> {
        let model = data.get("model")?;
        let text =
            |value: Option<&Value>| value.and_then(Value::as_str).unwrap_or_default().to_owned();
        let (provider, id) = (text(model.get("provider")), text(model.get("id")));
        if provider.is_empty() || id.is_empty() {
            return None;
        }
        Some(Self {
            provider,
            id,
            thinking: text(data.get("thinkingLevel")),
        })
    }

    /// Status bar text: `provider/id` plus the thinking level when set.
    #[must_use]
    pub fn label(&self) -> String {
        if self.thinking.is_empty() {
            format!("{}/{}", self.provider, self.id)
        } else {
            format!("{}/{} · {}", self.provider, self.id, self.thinking)
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn state_reply_gives_the_current_model_label() {
        let state = json!({ "model": { "provider": "anthropic", "id": "claude-opus-4-7" },
                            "thinkingLevel": "medium" });
        assert_eq!(
            CurrentModel::from_state(&state).map(|model| model.label()),
            Some("anthropic/claude-opus-4-7 · medium".to_owned())
        );
        assert_eq!(
            CurrentModel::from_state(&json!({ "echoed": "get_state" })),
            None
        );
    }
}
