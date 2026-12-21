//! The transcript state: a pure model over the session wire. The window
//! renders this; the daemon client feeds it. No transport, no rendering.

use serde_json::Value;

/// One row in the visible transcript.
#[derive(Debug, Clone, PartialEq)]
pub enum TranscriptRow {
    /// A user prompt.
    User { text: String },
    /// Assistant output, split into text and thinking blocks in wire order.
    Assistant {
        text: String,
        thinking: String,
        has_tool_calls: bool,
    },
    /// A pending tool call (its result has not arrived yet).
    ToolCall {
        id: String,
        name: String,
        arguments: String,
    },
    /// A finished tool call.
    ToolResult {
        tool_call_id: String,
        tool_name: String,
        text: String,
        is_error: bool,
    },
}

impl TranscriptRow {
    pub fn key(&self) -> String {
        match self {
            Self::User { text } => format!("user:{text}"),
            Self::Assistant {
                text,
                thinking,
                has_tool_calls,
            } => {
                format!("assistant:{text}|{thinking}|{has_tool_calls}")
            }
            Self::ToolCall { id, .. } => format!("tool-call:{id}"),
            Self::ToolResult { tool_call_id, .. } => format!("tool-result:{tool_call_id}"),
        }
    }
}

/// The whole transcript, snapshot-filled then event-updated.
#[derive(Debug, Clone, Default)]
pub struct TranscriptModel {
    rows: Vec<TranscriptRow>,
    /// Set when a session replaced or resynced and the rows were rebuilt.
    generation: u64,
    /// True between an assistant `message_start` and its `message_end`: the
    /// trailing assistant row is the one being streamed.
    streaming: bool,
}

impl TranscriptModel {
    pub fn rows(&self) -> &[TranscriptRow] {
        &self.rows
    }

    pub fn generation(&self) -> u64 {
        self.generation
    }

    /// Replace the rows with a snapshot's message list (`messages` from a
    /// `session_snapshot_chunk`, or the `messages` array of a resync).
    /// Returns whether the rows changed.
    pub fn fill_snapshot(&mut self, messages: &[Value]) -> bool {
        let rows = messages.iter().filter_map(message_row).collect::<Vec<_>>();
        let changed = rows != self.rows;
        self.streaming = false;
        if changed {
            self.rows = rows;
            self.generation += 1;
        }
        changed
    }

    /// Apply one live session event; ignores shapes the model does not
    /// render (roster pings and so on). Returns whether the rows changed,
    /// so callers only repaint on real turns.
    pub fn apply_event(&mut self, event: &Value) -> bool {
        let kind = event
            .get("type")
            .and_then(Value::as_str)
            .unwrap_or_default();
        match kind {
            "message_start" | "message_update" | "message_end" => {
                self.apply_message_event(kind, event)
            }
            "message" => self.push_deduped(event),
            "message_delta" | "text_delta" => {
                // Streaming text: fold into the trailing assistant row.
                let Some(delta) = event.get("delta").and_then(Value::as_str) else {
                    return false;
                };
                match self.rows.last_mut() {
                    Some(TranscriptRow::Assistant { text, .. }) if !delta.is_empty() => {
                        text.push_str(delta);
                        true
                    }
                    _ => false,
                }
            }
            _ => false,
        }
    }

    /// Append a row unless an identical one exists (replayed events).
    fn push_deduped(&mut self, event: &Value) -> bool {
        let Some(row) = message_row(&event.get("message").cloned().unwrap_or(Value::Null)) else {
            return false;
        };
        let key = row.key();
        if self.rows.iter().any(|existing| existing.key() == key) {
            return false;
        }
        self.rows.push(row);
        true
    }

    /// The real daemon lifecycle: `message_start` opens a row, `message_update`
    /// carries the full text so far in `message`, `message_end` the final text.
    /// Assistant events always edit the one open row, never add another.
    fn apply_message_event(&mut self, kind: &str, event: &Value) -> bool {
        let message = event.get("message").cloned().unwrap_or(Value::Null);
        let Some(row) = message_row(&message) else {
            return false;
        };
        if !matches!(row, TranscriptRow::Assistant { .. }) {
            // A start always adds a row (the same text may be sent twice); the
            // update and end of that message repeat the row just added.
            if kind != "message_start" && self.rows.last() == Some(&row) {
                return false;
            }
            self.rows.push(row);
            return true;
        }
        let open =
            self.streaming && matches!(self.rows.last(), Some(TranscriptRow::Assistant { .. }));
        if kind == "message_end" {
            self.streaming = false;
        } else if kind == "message_start" {
            self.streaming = true;
        }
        if open {
            let last = self.rows.last_mut().expect("open row exists");
            if *last == row {
                return false;
            }
            *last = row;
            return true;
        }
        if kind == "message_end" && self.rows.last() == Some(&row) {
            return false;
        }
        self.rows.push(row);
        true
    }
}

/// Turn one wire message (`UserMessage`/`AssistantMessage`/…, either a
/// snapshot `AgentMessage` or an event's embedded message) into zero or
/// one transcript row. Unknown shapes map to nothing rather than erroring:
/// the transcript keeps flowing.
fn message_row(message: &Value) -> Option<TranscriptRow> {
    let role = message.get("role").and_then(Value::as_str)?;
    match role {
        "user" => {
            let text = user_text(message.get("content")?);
            (!text.is_empty()).then_some(TranscriptRow::User { text })
        }
        "assistant" => {
            let mut text = String::new();
            let mut thinking = String::new();
            let mut has_tool_calls = false;
            if let Some(blocks) = message.get("content").and_then(Value::as_array) {
                for block in blocks {
                    match block.get("type").and_then(Value::as_str) {
                        Some("text") => {
                            if let Some(chunk) = block.get("text").and_then(Value::as_str) {
                                text.push_str(chunk);
                            }
                        }
                        Some("thinking") => {
                            if let Some(chunk) = block.get("thinking").and_then(Value::as_str) {
                                thinking.push_str(chunk);
                            }
                        }
                        Some("toolUse") | Some("tool_use") => has_tool_calls = true,
                        _ => {}
                    }
                }
            }
            Some(TranscriptRow::Assistant {
                text,
                thinking,
                has_tool_calls,
            })
        }
        "toolResult" => {
            let text = user_text(message.get("content")?);
            Some(TranscriptRow::ToolResult {
                tool_call_id: message
                    .get("toolCallId")
                    .and_then(Value::as_str)
                    .unwrap_or_default()
                    .to_owned(),
                tool_name: message
                    .get("toolName")
                    .and_then(Value::as_str)
                    .unwrap_or_default()
                    .to_owned(),
                text,
                is_error: message
                    .get("isError")
                    .and_then(Value::as_bool)
                    .unwrap_or(false),
            })
        }
        _ => None,
    }
}

/// User content is a string or a block array; take the text parts.
fn user_text(content: &Value) -> String {
    match content {
        Value::String(text) => text.clone(),
        Value::Array(blocks) => blocks
            .iter()
            .filter_map(|block| {
                let kind = block.get("type").and_then(Value::as_str)?;
                if kind == "text" {
                    block.get("text").and_then(Value::as_str)
                } else {
                    None
                }
            })
            .collect::<Vec<_>>()
            .join(""),
        _ => String::new(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn snapshot_fill_builds_rows_in_wire_order() {
        let mut model = TranscriptModel::default();
        model.fill_snapshot(&[
            json!({ "role": "user", "content": "list the files", "timestamp": 1 }),
            json!({ "role": "assistant", "content": [
                { "type": "thinking", "thinking": "plan first" },
                { "type": "text", "text": "here are the files" },
                { "type": "toolUse", "id": "t1", "name": "ls", "input": {} }
            ]}),
            json!({ "role": "toolResult", "toolCallId": "t1", "toolName": "ls", "content": [{ "type": "text", "text": "a.rs b.rs" }], "isError": false, "timestamp": 2 }),
        ]);
        assert_eq!(model.rows().len(), 3, "rows: {:?}", model.rows());
        assert!(
            matches!(&model.rows()[0], TranscriptRow::User { text } if text == "list the files"),
            "rows: {:?}",
            model.rows()
        );
        assert!(
            matches!(&model.rows()[1], TranscriptRow::Assistant { text, thinking, has_tool_calls }
            if text == "here are the files" && thinking == "plan first" && *has_tool_calls)
        );
        assert!(
            matches!(&model.rows()[2], TranscriptRow::ToolResult { tool_call_id, tool_name, text, is_error }
            if tool_call_id == "t1" && tool_name == "ls" && text == "a.rs b.rs" && !*is_error)
        );
        assert_eq!(model.generation(), 1);
    }

    #[test]
    fn live_events_append_and_dedup() {
        let mut model = TranscriptModel::default();
        model.apply_event(&json!({
            "type": "message",
            "message": { "role": "user", "content": "hello" }
        }));
        // The same event id replayed must not duplicate the row.
        model.apply_event(&json!({
            "type": "message",
            "message": { "role": "user", "content": "hello" }
        }));
        assert_eq!(model.rows().len(), 1);
        // A streaming delta folds into the trailing assistant row.
        model.apply_event(&json!({ "type": "message", "message": { "role": "assistant", "content": [{ "type": "text", "text": "answer" }] } }));
        model.apply_event(&json!({ "type": "message_delta", "delta": " continued" }));
        assert!(
            matches!(&model.rows()[1], TranscriptRow::Assistant { text, .. } if text == "answer continued")
        );
    }

    #[test]
    fn resync_replaces_rows() {
        let mut model = TranscriptModel::default();
        model.apply_event(
            &json!({ "type": "message", "message": { "role": "user", "content": "old session" } }),
        );
        model.fill_snapshot(&[json!({ "role": "user", "content": "replaced" })]);
        assert_eq!(model.rows().len(), 1);
        assert!(matches!(&model.rows()[0], TranscriptRow::User { text } if text == "replaced"));
        assert_eq!(model.generation(), 1);
    }

    #[test]
    fn tool_result_snapshot_row() {
        let mut model = TranscriptModel::default();
        model.fill_snapshot(&[json!({ "role": "toolResult", "toolCallId": "t1", "toolName": "ls", "content": [{ "type": "text", "text": "a.rs b.rs" }], "isError": false, "timestamp": 2 })]);
        assert_eq!(model.rows().len(), 1, "toolResult rows: {:?}", model.rows());
        assert!(
            matches!(&model.rows()[0], TranscriptRow::ToolResult { tool_call_id, .. } if tool_call_id == "t1")
        );
    }

    #[test]
    fn user_content_blocks_join_and_unknown_events_are_ignored() {
        let mut model = TranscriptModel::default();
        model.apply_event(&json!({
            "type": "message",
            "message": { "role": "user", "content": [{ "type": "text", "text": "two " }, { "type": "image", "url": "x" }, { "type": "text", "text": "parts" }] }
        }));
        assert!(matches!(&model.rows()[0], TranscriptRow::User { text } if text == "two parts"));
        model.apply_event(&json!({ "type": "session_resynced" }));
        assert_eq!(model.rows().len(), 1);
    }

    fn real_reply_events() -> Vec<Value> {
        let script: Value = serde_json::from_str(include_str!("../fixtures/stubd/reply-ok.json"))
            .expect("reply-ok.json parses");
        script["events"]
            .as_array()
            .expect("events")
            .iter()
            .map(|e| e["frame"]["event"].clone())
            .collect()
    }

    #[test]
    fn real_daemon_reply_renders_one_assistant_row() {
        let mut model = TranscriptModel::default();
        for event in real_reply_events() {
            model.apply_event(&event);
        }
        assert_eq!(
            model.rows(),
            &[
                TranscriptRow::User {
                    text: "hello".into()
                },
                TranscriptRow::Assistant {
                    text: "hi back".into(),
                    thinking: String::new(),
                    has_tool_calls: false
                },
            ]
        );
    }

    #[test]
    fn second_turn_adds_a_second_assistant_row() {
        let mut model = TranscriptModel::default();
        for _ in 0..2 {
            for event in real_reply_events() {
                model.apply_event(&event);
            }
        }
        let assistants = model
            .rows()
            .iter()
            .filter(|row| matches!(row, TranscriptRow::Assistant { .. }))
            .count();
        assert_eq!(assistants, 2, "rows: {:?}", model.rows());
    }

    #[test]
    fn empty_reply_does_not_crash_and_stays_one_row() {
        let mut model = TranscriptModel::default();
        let empty = json!({ "role": "assistant", "content": [], "timestamp": 2 });
        model.apply_event(&json!({ "type": "message_start", "message": empty }));
        model.apply_event(&json!({ "type": "message_end", "message": empty }));
        model.apply_event(&json!({ "type": "turn_end", "message": empty }));
        assert_eq!(model.rows().len(), 1);
    }

    #[test]
    fn the_same_user_text_sent_twice_makes_two_rows() {
        let mut model = TranscriptModel::default();
        let user = json!({ "role": "user", "content": [{ "type": "text", "text": "yes" }], "timestamp": 1 });
        for _ in 0..2 {
            model.apply_event(&json!({ "type": "message_start", "message": user }));
            model.apply_event(&json!({ "type": "message_end", "message": user }));
        }
        assert_eq!(model.rows().len(), 2, "rows: {:?}", model.rows());
    }
}
