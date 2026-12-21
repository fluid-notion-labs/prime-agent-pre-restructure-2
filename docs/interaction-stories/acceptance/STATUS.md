# Story status

Run: `cargo test -p pa-merida --test stories -- --nocapture` (filter with `STORY=<text>`). Last run: 47 passed, 0 failed, 17 skipped, plus 75 lib tests passing. The runner is `crates/pa-merida/tests/stories.rs`. Fixtures are in `crates/pa-merida/fixtures/stubd/`.

| story | passed | skipped | skip reason (tag) |
|---|---|---|---|
| ACC-01 start and connect | 3 | 1 | sidebar lists daemon sessions: sidebar shows the local forest (@needs-code) |
| ACC-02 send and reply | 3 | 0 | |
| ACC-03 chat while busy | 3 | 1 | busy mark after a rejected send (@needs-code) |
| ACC-04 error alert | 3 | 1 | real model failure shape: real `turn_end` has no `error` field (@real-daemon @needs-code) |
| ACC-05 daemon unreachable | 3 | 2 | no live session, wrong socket: no handling in `wiring.rs` (@needs-code) |
| ACC-06 switch session | 0 | 3 | start on chosen session needs a two-session stub (@needs-fixture); click and old-session events need session switching (@needs-code) |
| ACC-07 view picker | 4 | 0 | |
| ACC-08 tasks panel | 3 | 1 | selected row is not readable from the a11y tree (@needs-step) |
| ACC-09 settings menu | 3 | 0 | |
| ACC-10 long transcript | 1 | 2 | PageUp: the tree lists all rows, no scroll offset (@needs-step); follow the bottom (@needs-code) |
| ACC-11 quit and restart | 0 | 4 | three need the real daemon (@real-daemon); sidebar not re-seeded needs a state dir step (@needs-step) |
| ACC-12 chat shapes (new) | 3 | 0 | |
| stories/*.md (15 files, 20 scenarios) | 18 | 2 | early_input needs slow attach plus typing before Connected (@needs-step); sidebar_expansion needs a seeded forest (@needs-step) |

## What passed, and what it proves

- The reply path is checked end to end against `reply-ok` (real wire shapes): the assistant reply is one row with the full text, a second turn adds a second row, a streamed reply folds into one row, an empty reply keeps one row and does not break the composer.
- Several older stories only assert that a role exists after a key press (`composer_motions`, `transcript_scroll`). They pass, but they prove little. Strengthen them when the a11y tree exposes the state.
- Steps `a tree snapshot is saved as`, `merida is still running`, and `the daemon sends daemon_closing` are no-ops in the runner. ACC-05 "The daemon stops while merida is open" passes because the fixture closes the socket and the label `Disconnected` appears.

## Bugs found and fixed

- `TranscriptModel::apply_event` ignored `message_update` and `message_end`, so the assistant row stayed empty on a real daemon.
- A user message sent twice with the same text lost its second row (dedupe by text). Fixed.
- The wiring unit test `run_connects_attaches_and_streams_transcript_rows` expected `Busy(false)` on an assistant message. The app ends busy on `agent_end`. The test now sends `agent_end`.

## Next steps

1. Real-daemon test (@real-daemon): ACC-04 real failure, ACC-11 restart (three scenarios). Needs a daemon that can restart with persisted sessions.
2. @needs-code: daemon sessions in the sidebar, session switching (ACC-06), no-live-session and wrong-socket handling (ACC-05), busy mark after a rejected send (ACC-03), follow the bottom (ACC-10).
3. @needs-step (runner work): read selected row, read scroll offset, seed the sidebar forest, start with a state dir, type while Connecting.
4. @needs-fixture: a stub with two sessions and per-session snapshots (stubd has no per-session snapshot).
