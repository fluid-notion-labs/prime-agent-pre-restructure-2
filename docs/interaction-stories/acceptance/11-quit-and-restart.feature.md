# Feature: Quit and restart keep state sensible

| field | value |
|---|---|
| id | ACC-11 |
| priority | P1 |
| needs | real daemon (sessions persist in the daemon); stub cannot restart (it accepts one client) |
| status | needs-runner (real daemon) |
| wire events | `session_snapshot_chunk` with `messages` on attach, then `session_event` frames |

The transcript lives in the daemon session, not in merida. On restart merida attaches again and fills the transcript from the snapshot. Merida keeps its own sidebar database in its state dir (`paths.rs`); the demo project is seeded once. Local state not kept: the composer draft, the view filter, and the open panel.

## Scenario: Restart restores the conversation

`@real-daemon`

* Given merida is Connected and I sent "remember me" and the turn finished
* When I quit merida
* And I start merida again
* Then the label "Connected" exists within 10s
* And the list_item "remember me" in list "Transcript" exists within 5s
* And the assistant reply row exists in list "Transcript"

## Scenario: Restart while a turn is running

`@real-daemon`

* Given I sent a message and the label "Thinking" is visible
* When I quit merida and start it again
* Then the label "Connected" exists within 10s
* And the label "Thinking" exists within 5s if the daemon turn is still running (suspect: busy comes only from the next `agent_start`, so it may be missing until then)
* And the reply finishes and shows in the transcript

## Scenario: The sidebar is not re-seeded

`@needs-step`

Needs a runner step that points merida at a state dir holding a sidebar database, and a restart step.

* Given the sidebar database already exists in the merida state dir
* When I start merida
* Then the tree "sidebar" shows the same rows as before

## Scenario: Restart after the daemon was restarted

`@real-daemon`

* Given merida is Disconnected because the daemon stopped
* When the daemon is started again
* Then merida stays Disconnected until I restart it (suspect: merida has no reconnect loop; `wiring.rs` `run` connects once and `pump` returns when the event stream ends)
* When I restart merida
* Then the label "Connected" exists within 10s

