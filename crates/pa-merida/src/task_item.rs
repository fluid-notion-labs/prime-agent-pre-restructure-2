//! Task item: a single subagent row shaped for the tasklist view.
//!
//! Phase-1 source: the `get_rlm_children` response from the daemon (the
//! session-plane snapshot of all direct children).  No new types or events
//! in `pa-types` are needed; that change is deferred to the `merida-core`
//! stream.

use serde_json::Value;

/// The lifecycle status of one task (mirrors the rlm-child roster status).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum TaskStatus {
    Running,
    Completed,
    Error,
    Cancelled,
    Unknown,
}

impl TaskStatus {
    /// Parse the wire status string from `get_rlm_children`.
    #[must_use]
    pub fn from_str(s: &str) -> Self {
        match s {
            "running" => TaskStatus::Running,
            "completed" => TaskStatus::Completed,
            "error" => TaskStatus::Error,
            "cancelled" => TaskStatus::Cancelled,
            _ => TaskStatus::Unknown,
        }
    }

    /// Short glyph for the status strip.
    #[must_use]
    pub fn glyph(self) -> &'static str {
        match self {
            TaskStatus::Running => "⠋",
            TaskStatus::Completed => "✓",
            TaskStatus::Error => "✗",
            TaskStatus::Cancelled => "⊘",
            TaskStatus::Unknown => "○",
        }
    }

    /// Color key for the status (used by the panel palette).
    #[must_use]
    pub fn color_key(self) -> &'static str {
        match self {
            TaskStatus::Running => "accent",
            TaskStatus::Completed => "dim",
            TaskStatus::Error => "warn",
            TaskStatus::Cancelled => "muted",
            TaskStatus::Unknown => "muted",
        }
    }
}

/// One task row in the tasklist view.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct TaskItem {
    /// The rlm child id.
    pub id: String,
    /// Human-readable session name.
    pub name: String,
    /// Current lifecycle status.
    pub status: TaskStatus,
    /// How long the task has been running (ms).
    pub duration_ms: u64,
    /// Short answer preview, when the child has completed.
    pub answer_preview: Option<String>,
    /// Error text, when the child errored.
    pub error: Option<String>,
    /// Parent task id, when this is a nested subagent.
    pub parent_id: Option<String>,
}

impl TaskItem {
    /// Parse one entry from the `children` array in a `get_rlm_children`
    /// response.  Returns `None` when the required fields are absent.
    #[must_use]
    pub fn from_value(v: &Value) -> Option<Self> {
        let id = v.get("id")?.as_str()?.to_owned();
        let name = v
            .get("sessionName")
            .and_then(Value::as_str)
            .unwrap_or(&id)
            .to_owned();
        let status = v
            .get("status")
            .and_then(Value::as_str)
            .map(TaskStatus::from_str)
            .unwrap_or(TaskStatus::Unknown);
        let duration_ms = v
            .get("durationMs")
            .and_then(Value::as_u64)
            .unwrap_or(0);
        let answer_preview = v
            .get("answerPreview")
            .and_then(Value::as_str)
            .map(str::to_owned);
        let error = v
            .get("error")
            .and_then(Value::as_str)
            .map(str::to_owned);
        let parent_id = v
            .get("parentId")
            .and_then(Value::as_str)
            .filter(|s| !s.is_empty())
            .map(str::to_owned);
        Some(TaskItem {
            id,
            name,
            status,
            duration_ms,
            answer_preview,
            error,
            parent_id,
        })
    }

    /// Parse the full `get_rlm_children` response data into a task list.
    #[must_use]
    pub fn from_children_response(data: &Value) -> Vec<Self> {
        data.get("children")
            .and_then(Value::as_array)
            .map(|arr| arr.iter().filter_map(TaskItem::from_value).collect())
            .unwrap_or_default()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn parses_running_child() {
        let v = json!({
            "id": "child-1",
            "sessionName": "my-worker",
            "status": "running",
            "durationMs": 1234,
        });
        let item = TaskItem::from_value(&v).unwrap();
        assert_eq!(item.id, "child-1");
        assert_eq!(item.name, "my-worker");
        assert_eq!(item.status, TaskStatus::Running);
        assert_eq!(item.duration_ms, 1234);
        assert!(item.parent_id.is_none());
    }

    #[test]
    fn parses_completed_with_preview() {
        let v = json!({
            "id": "c2",
            "sessionName": "task-b",
            "status": "completed",
            "durationMs": 9000,
            "answerPreview": "done: 42 items",
            "parentId": "parent-1",
        });
        let item = TaskItem::from_value(&v).unwrap();
        assert_eq!(item.status, TaskStatus::Completed);
        assert_eq!(item.answer_preview.as_deref(), Some("done: 42 items"));
        assert_eq!(item.parent_id.as_deref(), Some("parent-1"));
    }

    #[test]
    fn from_children_response_handles_empty() {
        let data = json!({ "children": [] });
        assert!(TaskItem::from_children_response(&data).is_empty());
    }

    #[test]
    fn from_children_response_skips_invalid() {
        let data = json!({ "children": [
            { "id": "ok", "sessionName": "x", "status": "running", "durationMs": 0 },
            { "nope": "bad" },
        ]});
        let items = TaskItem::from_children_response(&data);
        assert_eq!(items.len(), 1);
    }
}
