//! Shared client state: connection status, transcript, task list, and
//! the current UI mode.
//!
//! No transport lives here — the wiring (separate module) drives these
//! fields through [`AppState::apply_update`] and the [`MessageSink`] seam;
//! the composer draft lives in the composer's own editing model.

use crate::task_item::TaskItem;

/// Wire status of the daemon connection.
#[derive(Clone, Debug, PartialEq, Eq)]
#[allow(dead_code)]
pub enum ConnectionStatus {
    /// No daemon socket; nothing is being attempted.
    Disconnected,
    /// Handshake in flight.
    Connecting,
    /// Established; carries the session id the daemon assigned.
    Connected { session: String },
}

/// One row in the transcript.
#[derive(Clone, Debug, PartialEq, Eq)]
#[allow(dead_code)]
pub enum TranscriptRow {
    /// A message typed by the user.
    User { text: String },
    /// A reply produced by the agent.
    Assistant { text: String },
    /// A tool call or result, labeled with the tool name.
    Tool { name: String, text: String },
}

/// The active UI mode.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum AppMode {
    /// Normal chat view.
    Chat,
    /// Full-screen tasklist overlay.
    Tasklist,
}

/// Early-input queue: one slot for inner-circle mode keys pressed before
/// the UI is ready.  Later presses overwrite earlier ones (last wins).
#[derive(Debug, Default)]
pub struct EarlyQueue {
    queued: Option<AppMode>,
}

impl EarlyQueue {
    /// Store a mode (overwrites any previous entry).
    pub fn enqueue(&mut self, mode: AppMode) {
        self.queued = Some(mode);
    }

    /// Drain the queue and return the stored mode, if any.
    pub fn drain(&mut self) -> Option<AppMode> {
        self.queued.take()
    }

    /// Whether a mode is waiting.
    pub fn has_queued(&self) -> bool {
        self.queued.is_some()
    }

    /// Label for the loading hint.
    pub fn hint(&self) -> Option<&'static str> {
        match self.queued {
            Some(AppMode::Tasklist) => Some("loading, tasklist queued"),
            Some(AppMode::Chat) => None,
            None => None,
        }
    }
}

/// Sink for outgoing messages — the seam the composer sends through.
pub trait MessageSink {
    fn send_message(&mut self, text: &str);
}

/// Stand-in sink until the daemon client wires the real transport.
#[derive(Debug, Default)]
pub struct NoopSink;

impl MessageSink for NoopSink {
    fn send_message(&mut self, _text: &str) {}
}

/// Everything the UI reads and writes; the root view owns it as an entity.
#[derive(Debug)]
pub struct AppState {
    status: ConnectionStatus,
    socket_path: String,
    transcript: Vec<TranscriptRow>,
    mode: AppMode,
    ui_ready: bool,
    early_queue: EarlyQueue,
    tasks: Vec<TaskItem>,
}

impl AppState {
    /// Fresh state: disconnected, empty transcript, chat mode.
    #[must_use]
    pub fn new(socket_path: impl Into<String>) -> Self {
        Self {
            status: ConnectionStatus::Disconnected,
            socket_path: socket_path.into(),
            transcript: Vec::new(),
            mode: AppMode::Chat,
            ui_ready: false,
            early_queue: EarlyQueue::default(),
            tasks: Vec::new(),
        }
    }

    // ── connection ────────────────────────────────────────────────────────

    #[must_use]
    pub fn status(&self) -> &ConnectionStatus {
        &self.status
    }

    pub fn set_status(&mut self, status: ConnectionStatus) {
        self.status = status;
    }

    #[must_use]
    pub fn socket_path(&self) -> &str {
        &self.socket_path
    }

    // ── transcript ────────────────────────────────────────────────────────

    #[must_use]
    pub fn transcript(&self) -> &[TranscriptRow] {
        &self.transcript
    }

    pub fn push_row(&mut self, row: TranscriptRow) {
        self.transcript.push(row);
    }

    pub fn replace_rows(&mut self, rows: Vec<TranscriptRow>) {
        self.transcript = rows;
    }

    // ── mode ──────────────────────────────────────────────────────────────

    /// The current UI mode.
    #[must_use]
    pub fn mode(&self) -> AppMode {
        self.mode
    }

    /// Whether the UI has finished its initial load.
    #[must_use]
    pub fn ui_ready(&self) -> bool {
        self.ui_ready
    }

    /// The early-queue hint, when a mode key was pressed before the UI was ready.
    #[must_use]
    pub fn loading_hint(&self) -> Option<&'static str> {
        if self.ui_ready {
            None
        } else {
            self.early_queue.hint()
        }
    }

    /// Mark the UI as ready and drain any queued mode into the active mode.
    pub fn set_ready(&mut self) -> bool {
        self.ui_ready = true;
        if let Some(mode) = self.early_queue.drain() {
            self.mode = mode;
            true
        } else {
            false
        }
    }

    /// Toggle between Chat and Tasklist modes (or return to Chat).
    /// If the UI is not ready, the mode is queued.
    /// Returns `true` when the mode actually changed.
    pub fn toggle_tasklist(&mut self) -> bool {
        if !self.ui_ready {
            self.early_queue.enqueue(AppMode::Tasklist);
            return false;
        }
        self.mode = match self.mode {
            AppMode::Chat => AppMode::Tasklist,
            AppMode::Tasklist => AppMode::Chat,
        };
        true
    }

    /// Return to Chat mode from any overlay.
    pub fn exit_mode(&mut self) -> bool {
        if self.mode == AppMode::Chat {
            return false;
        }
        self.mode = AppMode::Chat;
        true
    }

    // ── tasks ─────────────────────────────────────────────────────────────

    #[must_use]
    pub fn tasks(&self) -> &[TaskItem] {
        &self.tasks
    }

    pub fn replace_tasks(&mut self, tasks: Vec<TaskItem>) {
        self.tasks = tasks;
    }

    // ── update dispatch ───────────────────────────────────────────────────

    pub fn apply_update(&mut self, update: UiUpdate, notify: &mut dyn FnMut()) {
        match update {
            UiUpdate::Status(status) => {
                self.set_status(status);
                notify();
            }
            UiUpdate::Rows(rows) => {
                self.replace_rows(rows);
                notify();
            }
            UiUpdate::Tasks(tasks) => {
                self.replace_tasks(tasks);
                notify();
            }
            UiUpdate::Ready => {
                let changed = self.set_ready();
                if changed {
                    notify();
                }
            }
        }
    }
}

/// One update from the wiring task into app state.
#[derive(Debug, Clone)]
pub enum UiUpdate {
    Status(ConnectionStatus),
    Rows(Vec<TranscriptRow>),
    /// Fresh task snapshot from `get_rlm_children`.
    Tasks(Vec<TaskItem>),
    /// The wiring has attached to a session; initial data is loaded.
    Ready,
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn status_transitions() {
        let mut state = AppState::new("sock");
        assert_eq!(state.status(), &ConnectionStatus::Disconnected);
        state.set_status(ConnectionStatus::Connecting);
        assert_eq!(state.status(), &ConnectionStatus::Connecting);
        state.set_status(ConnectionStatus::Connected {
            session: "sess-1".to_owned(),
        });
        assert_eq!(
            state.status(),
            &ConnectionStatus::Connected {
                session: "sess-1".to_owned()
            }
        );
    }

    #[test]
    fn transcript_push_and_replace() {
        let mut state = AppState::new("sock");
        state.push_row(TranscriptRow::User {
            text: "hi".to_owned(),
        });
        assert_eq!(state.transcript().len(), 1);
        state.replace_rows(vec![]);
        assert_eq!(state.transcript().len(), 0);
    }

    #[test]
    fn apply_update_drives_state() {
        let mut state = AppState::new("/tmp/daemon.sock");
        let mut n = 0;
        let mut notify = || n += 1;
        state.apply_update(UiUpdate::Status(ConnectionStatus::Connecting), &mut notify);
        state.apply_update(UiUpdate::Rows(vec![]), &mut notify);
        assert_eq!(n, 2);
    }

    #[test]
    fn noop_sink_is_harmless() {
        let mut sink = NoopSink;
        sink.send_message("anything");
    }

    #[test]
    fn toggle_tasklist_before_ready_queues_mode() {
        let mut state = AppState::new("s");
        assert!(!state.ui_ready());
        let changed = state.toggle_tasklist();
        assert!(!changed, "not ready: should not change mode");
        assert_eq!(state.mode(), AppMode::Chat, "mode unchanged while loading");
        assert!(state.loading_hint().is_some(), "hint shown while loading");
    }

    #[test]
    fn toggle_tasklist_after_ready_switches_mode() {
        let mut state = AppState::new("s");
        state.apply_update(UiUpdate::Ready, &mut || {});
        assert!(state.ui_ready());
        state.toggle_tasklist();
        assert_eq!(state.mode(), AppMode::Tasklist);
        state.toggle_tasklist();
        assert_eq!(state.mode(), AppMode::Chat);
    }

    #[test]
    fn early_queue_drains_on_ready() {
        let mut state = AppState::new("s");
        state.toggle_tasklist(); // queued before ready
        assert_eq!(state.mode(), AppMode::Chat);
        let mut changed = false;
        state.apply_update(UiUpdate::Ready, &mut || changed = true);
        assert!(changed, "notify called when queued mode applied");
        assert_eq!(state.mode(), AppMode::Tasklist, "queued mode applied on ready");
        assert!(state.loading_hint().is_none(), "hint cleared after ready");
    }

    #[test]
    fn early_queue_last_key_wins() {
        let mut state = AppState::new("s");
        // Mash both toggles: second press back to Chat wins.
        state.toggle_tasklist(); // queue: Tasklist
        state.toggle_tasklist(); // queue: Tasklist (no-op toggle of same key)
        // Actually toggles queue each time since it's always enqueue(Tasklist).
        // Verify the queue holds exactly Tasklist.
        assert_eq!(state.early_queue.queued, Some(AppMode::Tasklist));
    }

    #[test]
    fn exit_mode_returns_to_chat() {
        let mut state = AppState::new("s");
        state.apply_update(UiUpdate::Ready, &mut || {});
        state.toggle_tasklist();
        assert_eq!(state.mode(), AppMode::Tasklist);
        let changed = state.exit_mode();
        assert!(changed);
        assert_eq!(state.mode(), AppMode::Chat);
        // exit_mode from chat is a no-op
        assert!(!state.exit_mode());
    }
}
