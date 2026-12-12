//! Shared client state: connection status and transcript.
//!
//! No transport lives here — the wiring (separate module) drives these
//! fields through [`AppState::apply_update`] and the [`MessageSink`] seam;
//! the composer draft lives in the composer's own editing model.

/// Wire status of the daemon connection.
///
/// `Connecting`/`Connected` are constructed only by the daemon client (dead
/// here by design — no transport lives in the skeleton).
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
///
/// `Assistant`/`Tool` arrive only from the daemon client (dead here by design
/// — no transport lives in the skeleton).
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

/// Sink for outgoing messages — the seam the composer sends through.
///
/// The daemon client provides the real implementation; until it lands,
/// [`NoopSink`] keeps Enter harmless.
pub trait MessageSink {
    /// Hand `text` to the transport layer.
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
    last_error: Option<String>,
}

impl AppState {
    /// Fresh state: disconnected, empty transcript, endpoint `socket_path`.
    #[must_use]
    pub fn new(socket_path: impl Into<String>) -> Self {
        Self {
            status: ConnectionStatus::Disconnected,
            socket_path: socket_path.into(),
            transcript: Vec::new(),
            last_error: None,
        }
    }

    /// Current connection status.
    #[must_use]
    pub fn status(&self) -> &ConnectionStatus {
        &self.status
    }

    /// Move to a new connection status.
    pub fn set_status(&mut self, status: ConnectionStatus) {
        self.status = status;
    }

    /// Daemon endpoint shown in the status bar.
    #[must_use]
    pub fn socket_path(&self) -> &str {
        &self.socket_path
    }

    /// The latest send failure, shown in the status bar until the transcript moves.
    #[must_use]
    pub fn last_error(&self) -> Option<&str> {
        self.last_error.as_deref()
    }

    /// Transcript rows, oldest first.
    #[must_use]
    pub fn transcript(&self) -> &[TranscriptRow] {
        &self.transcript
    }

    /// Append a rendered row to the transcript.
    pub fn push_row(&mut self, row: TranscriptRow) {
        self.transcript.push(row);
    }

    /// Replace the whole transcript from the wiring's demuxed model.
    pub fn replace_rows(&mut self, rows: Vec<TranscriptRow>) {
        self.transcript = rows;
    }

    /// Apply one update pushed by the wiring task.
    pub fn apply_update(&mut self, update: UiUpdate, notify: &mut dyn FnMut()) {
        match update {
            UiUpdate::Status(status) => {
                self.set_status(status);
                notify();
            }
            UiUpdate::Rows(rows) => {
                self.last_error = None;
                self.replace_rows(rows);
                notify();
            }
            UiUpdate::Error(message) => {
                self.last_error = Some(message);
                notify();
            }
        }
    }
}

/// One update from the wiring task into app state.
#[derive(Debug, Clone)]
pub enum UiUpdate {
    /// A connection-status transition.
    Status(ConnectionStatus),
    /// The full demuxed transcript, oldest first.
    Rows(Vec<TranscriptRow>),
    /// A prompt the daemon rejected or could not be sent; the connection is fine.
    Error(String),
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
        state.push_row(TranscriptRow::Assistant {
            text: "hello".to_owned(),
        });
        state.push_row(TranscriptRow::Tool {
            name: "bash".to_owned(),
            text: "ran once".to_owned(),
        });
        assert_eq!(state.transcript().len(), 3);

        state.replace_rows(vec![TranscriptRow::User {
            text: "fresh".to_owned(),
        }]);
        assert_eq!(
            state.transcript(),
            &[TranscriptRow::User {
                text: "fresh".to_owned()
            }]
        );
    }

    #[test]
    fn apply_update_drives_status_and_rows() {
        let mut state = AppState::new("/tmp/daemon.sock");
        let mut notify_count = 0;
        let mut notify = || notify_count += 1;

        state.apply_update(UiUpdate::Status(ConnectionStatus::Connecting), &mut notify);
        state.apply_update(
            UiUpdate::Rows(vec![TranscriptRow::Assistant {
                text: "hey".to_owned(),
            }]),
            &mut notify,
        );
        assert_eq!(state.status(), &ConnectionStatus::Connecting);
        assert_eq!(state.socket_path(), "/tmp/daemon.sock");
        assert_eq!(state.transcript().len(), 1);
        assert_eq!(notify_count, 2);
    }

    #[test]
    fn noop_sink_is_harmless() {
        let mut sink = NoopSink;
        sink.send_message("anything");
    }
}
