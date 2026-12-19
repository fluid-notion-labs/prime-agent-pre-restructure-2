# Merida acceptance stories

End-to-end user workflows for merida (the `pa-merida` desktop chat app), written in the story grammar of `../LANGUAGE.md`. Each file has a header table with id, priority, needs, status, and the wire events it depends on. Nothing here has been run by a story runner. The runner that exists is the headless gpui test `crates/pa-merida/tests/a11y_headless.rs` plus the stub daemon `pa-merida-stubd` (`crates/pa-merida/src/bin/stubd.rs`, fixtures in `crates/pa-merida/fixtures/stubd/`).

Status values: `written` (steps match current UI names), `needs-runner` (steps are fine, a fixture or runner piece is missing), `needs-code` (merida lacks the behavior).

## Index

| story | id | priority | runnable now in stub? | needs real daemon? | status |
|---|---|---|---|---|---|
| [01-start-and-connect](01-start-and-connect.feature.md) | ACC-01 | P0 | yes (sidebar-sessions scenario: no) | no | written |
| [02-chat-send-and-reply](02-chat-send-and-reply.feature.md) | ACC-02 | P0 | no (fixture `reply-ok` missing, and code gap 1) | no (a real run is a good second check) | needs-code |
| [03-chat-while-busy](03-chat-while-busy.feature.md) | ACC-03 | P0 | partly (reject: yes; queue: fixture `busy-queue` missing) | no | written / needs-runner |
| [04-daemon-error-alert](04-daemon-error-alert.feature.md) | ACC-04 | P0 | yes (stub shape only) | yes, for the real error shape | written / needs-code |
| [05-daemon-unreachable](05-daemon-unreachable.feature.md) | ACC-05 | P1 | no (needs a runner without a daemon; wiring unit test only) | no | written / needs-code |
| [06-switch-session](06-switch-session.feature.md) | ACC-06 | P2 | no | no (stub with two sessions is enough) | needs-code |
| [07-view-picker](07-view-picker.feature.md) | ACC-07 | P2 | yes | no | written |
| [08-tasks-panel](08-tasks-panel.feature.md) | ACC-08 | P2 | yes | no | written |
| [09-settings-menu](09-settings-menu.feature.md) | ACC-09 | P2 | yes | no | written |
| [10-long-transcript-scroll](10-long-transcript-scroll.feature.md) | ACC-10 | P2 | no (fixture `long-history` missing) | no | needs-runner |
| [11-quit-and-restart](11-quit-and-restart.feature.md) | ACC-11 | P1 | no (stub accepts one client) | yes | needs-runner |

"Runnable now in stub" means the steps can be driven with the headless test helpers and an existing fixture. It does not mean a test exists for every scenario. The older ported stories are in `../stories/`.

## Real wire events

Wire shapes used (from `crates/pa-core/src/session_engine/session_events.rs:123-165` and `crates/pa-daemon/src/acp/daemon.rs:3814-3840`). Each reaches merida inside the frame `{"type":"session_event","activeSessionId":"<id>","event":{...}}`:

| event `type` | fields |
|---|---|
| `agent_start` | none |
| `message_start` | `message` |
| `message_update` | `message` (the partial message), `assistantMessageEvent` = `{"type":"text_delta","contentIndex":<n>,"delta":"<text>"}` |
| `message_end` | `message` |
| `turn_end` | `message`, `toolResults` |
| `agent_end` | `messages`, `aborted` (only when true) |

The stub fixtures (`busy-reject`, `turn-error`, `error-then-ok`) use `turn_started` and a top-level `error` on `turn_end`. Neither is a real daemon event. New fixtures must use the shapes above.

## Missing from merida to make these pass

Labelled `suspect` unless the cause was read in the code. Line numbers are from this branch and approximate. Nothing was run or built.

1. **Reply never renders (read)**: `TranscriptModel::apply_event` (`crates/pa-merida/src/transcript.rs:82-110`) handles `message_start`, `message`, `message_delta`, `text_delta`. The real daemon sends `message_update` (delta in `assistantMessageEvent`, full partial in `message`) and `message_end`. Both are ignored. An assistant `message_start` with empty content makes an empty assistant row, and the final text is never added. Blocks ACC-02.
2. **Streaming would duplicate rows (suspect)**: `TranscriptRow::key()` includes the text (`transcript.rs:28-40`), and `apply_event` dedups by key. A fix that handles `message_update` by pushing the new message adds one row per update. It must update the last assistant row instead.
3. **Real model error shows no alert (suspect)**: `wire_update` (`wiring.rs:296-300`) raises the alert only for a top-level string `error` on `turn_end`. The real `turn_end` has `message` and `toolResults` (`session_events.rs:139-144`). Where the daemon puts a model failure was not read. Blocks ACC-04 on a real daemon.
4. **No session and wrong socket stall (read)**: `wiring.rs:65-67` returns silently when no session can be attached, so the status stays Connecting. `main.rs:43` uses `default_daemon_socket_path()` and ignores `PRIME_AGENT_DAEMON_SOCKET` (fix `5f5cfca8b` is not in this branch, per the scout notes; not re-checked). Blocks ACC-05.
5. **Busy sticks after a failed send (suspect)**: `wiring.rs:231` sets Busy(true) on every send. The failure branch (`wiring.rs:243`) sends only the error. `Thinking` may stay on until an `agent_end` that never comes. Affects ACC-03, ACC-04.
6. **Sidebar is not a session list (read)**: `SidebarView` shows the seeded chronicle demo project (`project_tree.rs`). Merida attaches to one session at start (`wiring.rs:97-138`). No session switch exists. ACC-06 and the sessions scenario of ACC-01 need this.
7. **Disconnected send is silent (suspect)**: the composer echoes the row and pushes to the outbox (`composer.rs:56-67`). With no pump running nothing drains it, and no alert shows.
8. **No reconnect, no follow-the-bottom scroll (suspect)**: no reconnect loop and no scroll-to-bottom on new rows were found. Affects ACC-10, ACC-11.
9. **Local echo can flash away (suspect)**: `Composer::send` pushes a local user row, then any `Rows` update replaces all rows with the model's rows (`app_state.rs` `replace_rows`). Until the daemon echoes the user `message_start`, the local row can disappear.
10. **Runner pieces missing**: fixtures `reply-ok`, `busy-queue`, `long-history`, `turn-error-real`, `idle-session`; a runner step for "exactly one list_item with description"; scroll-offset read; no story runner exists at all (`make merida-stories` points at a missing script, per the scout notes; not re-checked).

## Not verified

Nothing in these files was executed. Accessibility names were read from the source (`status_bar.rs`, `composer.rs`, `transcript_view.rs`, `view_picker.rs`, `tasks_panel.rs`, `settings_menu.rs`, `sidebar.rs`). Wire shapes were read from `session_events.rs` and the `daemon.rs` tests, not captured from a live daemon.
