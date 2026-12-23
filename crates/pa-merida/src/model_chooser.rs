//! Model chooser data: the daemon's model list, the session's current model,
//! and the chooser's own navigation state (provider step, model step, flat
//! search). Pure logic; [`crate::model_chooser_view`] renders it.
//!
//! The provider list comes only from the daemon's `get_available_models`
//! reply, so a provider with no credential never appears and a new provider
//! shows up without a code change.

use serde_json::Value;

/// One selectable model from `get_available_models`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ModelEntry {
    pub provider: String,
    pub id: String,
    pub name: String,
    pub context_window: u64,
    pub reasoning: bool,
}

impl ModelEntry {
    /// The models in a `get_available_models` reply (`{ models: [...] }`),
    /// in daemon order. Entries without a provider or id are skipped.
    #[must_use]
    pub fn from_reply(data: &Value) -> Vec<Self> {
        let Some(models) = data.get("models").and_then(Value::as_array) else {
            return Vec::new();
        };
        models
            .iter()
            .filter_map(|model| {
                let text = |key: &str| model.get(key).and_then(Value::as_str).unwrap_or_default();
                let (provider, id) = (text("provider"), text("id"));
                if provider.is_empty() || id.is_empty() {
                    return None;
                }
                Some(Self {
                    provider: provider.to_owned(),
                    id: id.to_owned(),
                    name: if text("name").is_empty() {
                        id
                    } else {
                        text("name")
                    }
                    .to_owned(),
                    context_window: model
                        .get("contextWindow")
                        .and_then(Value::as_u64)
                        .unwrap_or_default(),
                    reasoning: model
                        .get("reasoning")
                        .and_then(Value::as_bool)
                        .unwrap_or_default(),
                })
            })
            .collect()
    }

    /// Context window as `8k`, `200k`, `1M`; empty when unknown.
    #[must_use]
    pub fn context_label(&self) -> String {
        match self.context_window {
            0 => String::new(),
            tokens if tokens >= 1_000_000 => format!("{}M", tokens / 1_000_000),
            tokens => format!("{}k", tokens / 1_000),
        }
    }

    fn search_text(&self) -> String {
        format!("{} {} {}", self.provider, self.id, self.name).to_lowercase()
    }
}

/// Which list the chooser shows.
#[derive(Debug, Default, Clone, Copy, PartialEq, Eq)]
pub enum ChooserStep {
    /// Providers (or, while a query is typed, a flat model search).
    #[default]
    Provider,
    /// The models of the chosen provider.
    Model,
}

/// One row the chooser shows.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ChooserRow {
    Provider { name: String, models: usize },
    Model(ModelEntry),
}

/// What Enter did.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ChooserCommit {
    /// Nothing to act on (no rows), or the step moved on to the models.
    None,
    /// The user picked this model.
    Select { provider: String, model_id: String },
}

/// Chooser state: the loaded list, the step, the query, the highlight.
#[derive(Debug, Default)]
pub struct ChooserState {
    models: Option<Vec<ModelEntry>>,
    step: ChooserStep,
    provider: String,
    query: String,
    selected: usize,
}

impl ChooserState {
    /// Reset to the provider step with an empty query. The model list is
    /// kept so the last list shows while the new one loads.
    pub fn open(&mut self) {
        self.step = ChooserStep::Provider;
        self.provider.clear();
        self.query.clear();
        self.selected = 0;
    }

    /// Replace the list with the daemon's latest.
    pub fn set_models(&mut self, models: Vec<ModelEntry>) {
        self.models = Some(models);
        self.selected = self.selected.min(self.rows().len().saturating_sub(1));
    }

    /// Whether a model list has arrived since merida started.
    #[must_use]
    pub fn is_loaded(&self) -> bool {
        self.models.is_some()
    }

    #[must_use]
    pub fn step(&self) -> ChooserStep {
        self.step
    }

    /// The provider whose models the Model step lists.
    #[must_use]
    pub fn provider(&self) -> &str {
        &self.provider
    }

    #[must_use]
    pub fn query(&self) -> &str {
        &self.query
    }

    #[must_use]
    pub fn selected(&self) -> usize {
        self.selected
    }

    /// Rows for the step and query. Provider step with no query: one row per
    /// provider, in daemon order. With a query (either step): models whose
    /// provider, id or name hold every query word.
    #[must_use]
    pub fn rows(&self) -> Vec<ChooserRow> {
        let Some(models) = &self.models else {
            return Vec::new();
        };
        let query = self.query.to_lowercase();
        let words: Vec<&str> = query.split_whitespace().collect();
        let in_scope = |model: &&ModelEntry| {
            (self.step() == ChooserStep::Provider || model.provider == self.provider) && {
                let text = model.search_text();
                words.iter().all(|word| text.contains(word))
            }
        };
        if self.step() == ChooserStep::Provider && words.is_empty() {
            let mut counts: Vec<(&str, usize)> = Vec::new();
            for model in models {
                match counts.iter_mut().find(|(name, _)| *name == model.provider) {
                    Some((_, count)) => *count += 1,
                    None => counts.push((&model.provider, 1)),
                }
            }
            return counts
                .into_iter()
                .map(|(name, count)| ChooserRow::Provider {
                    name: name.to_owned(),
                    models: count,
                })
                .collect();
        }
        models
            .iter()
            .filter(in_scope)
            .cloned()
            .map(ChooserRow::Model)
            .collect()
    }

    pub fn push_text(&mut self, text: &str) {
        self.query.push_str(text);
        self.selected = 0;
    }

    /// Backspace: delete a query char; on an empty query in the Model step,
    /// go back to the providers. Returns whether anything changed.
    pub fn backspace(&mut self) -> bool {
        if self.query.pop().is_some() {
            self.selected = 0;
            return true;
        }
        if self.step() == ChooserStep::Model {
            self.step = ChooserStep::Provider;
            self.provider.clear();
            self.selected = 0;
            return true;
        }
        false
    }

    /// Move the highlight by `delta`, clamped to the rows.
    pub fn move_selection(&mut self, delta: isize) {
        let last = self.rows().len().saturating_sub(1);
        self.selected = self.selected.saturating_add_signed(delta).min(last);
    }

    /// Enter on the highlighted row: a provider row opens its models, a
    /// model row is the pick.
    pub fn commit(&mut self) -> ChooserCommit {
        match self.rows().get(self.selected).cloned() {
            Some(ChooserRow::Provider { name, .. }) => {
                self.step = ChooserStep::Model;
                self.provider = name;
                self.query.clear();
                self.selected = 0;
                ChooserCommit::None
            }
            Some(ChooserRow::Model(model)) => ChooserCommit::Select {
                provider: model.provider,
                model_id: model.id,
            },
            None => ChooserCommit::None,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    fn reply() -> Value {
        json!({ "models": [
            { "provider": "anthropic", "id": "claude-sonnet-5-5", "name": "Claude Sonnet 5.5",
              "reasoning": true, "contextWindow": 200000 },
            { "provider": "anthropic", "id": "claude-opus-4-7", "name": "Claude Opus 4.7",
              "reasoning": true, "contextWindow": 1000000 },
            { "provider": "local", "id": "llama-3-8b", "reasoning": false, "contextWindow": 8192 },
            { "provider": "", "id": "orphan" },
        ] })
    }

    fn loaded() -> ChooserState {
        let mut chooser = ChooserState::default();
        chooser.open();
        chooser.set_models(ModelEntry::from_reply(&reply()));
        chooser
    }

    #[test]
    fn reply_parses_models_and_skips_entries_without_a_provider() {
        let models = ModelEntry::from_reply(&reply());
        assert_eq!(
            models,
            vec![
                ModelEntry {
                    provider: "anthropic".into(),
                    id: "claude-sonnet-5-5".into(),
                    name: "Claude Sonnet 5.5".into(),
                    context_window: 200_000,
                    reasoning: true,
                },
                ModelEntry {
                    provider: "anthropic".into(),
                    id: "claude-opus-4-7".into(),
                    name: "Claude Opus 4.7".into(),
                    context_window: 1_000_000,
                    reasoning: true,
                },
                ModelEntry {
                    provider: "local".into(),
                    id: "llama-3-8b".into(),
                    name: "llama-3-8b".into(),
                    context_window: 8192,
                    reasoning: false,
                },
            ]
        );
        assert_eq!(
            models
                .iter()
                .map(ModelEntry::context_label)
                .collect::<Vec<_>>(),
            ["200k", "1M", "8k"]
        );
    }

    #[test]
    fn providers_come_from_the_list_with_counts() {
        assert_eq!(
            loaded().rows(),
            vec![
                ChooserRow::Provider {
                    name: "anthropic".into(),
                    models: 2
                },
                ChooserRow::Provider {
                    name: "local".into(),
                    models: 1
                },
            ]
        );
    }

    #[test]
    fn a_new_provider_appears_without_code_changes() {
        let mut chooser = loaded();
        let mut models = ModelEntry::from_reply(&reply());
        models.push(ModelEntry {
            provider: "openrouter".into(),
            id: "z-ai/glm-5.3".into(),
            name: "GLM 5.3".into(),
            context_window: 128_000,
            reasoning: false,
        });
        chooser.set_models(models);
        assert_eq!(chooser.rows().len(), 3);
    }

    #[test]
    fn enter_on_a_provider_lists_its_models_and_backspace_returns() {
        let mut chooser = loaded();
        assert_eq!(chooser.commit(), ChooserCommit::None);
        assert_eq!(chooser.step(), ChooserStep::Model);
        assert_eq!(chooser.provider(), "anthropic");
        assert_eq!(chooser.rows().len(), 2);
        assert!(chooser.backspace());
        assert_eq!(chooser.step(), ChooserStep::Provider);
        assert!(!chooser.backspace());
    }

    #[test]
    fn typing_in_the_provider_step_searches_all_models() {
        let mut chooser = loaded();
        chooser.push_text("sonnet");
        assert_eq!(
            chooser.commit(),
            ChooserCommit::Select {
                provider: "anthropic".into(),
                model_id: "claude-sonnet-5-5".into(),
            }
        );
    }

    #[test]
    fn query_words_all_have_to_match_provider_id_or_name() {
        let mut chooser = loaded();
        chooser.push_text("local 8b");
        assert_eq!(chooser.rows().len(), 1);
        chooser.push_text(" opus");
        assert!(chooser.rows().is_empty());
        assert_eq!(chooser.commit(), ChooserCommit::None);
    }

    #[test]
    fn selection_is_clamped_to_the_rows() {
        let mut chooser = loaded();
        chooser.move_selection(5);
        assert_eq!(chooser.selected(), 1);
        chooser.move_selection(-5);
        assert_eq!(chooser.selected(), 0);
    }
}
