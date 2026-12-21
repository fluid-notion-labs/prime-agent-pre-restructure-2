# Feature: Switch session and the transcript changes

| field | value |
|---|---|
| id | ACC-06 |
| priority | P2 |
| needs | daemon with two live sessions; stub fixture with two sessions and distinct snapshots (NEW) |
| status | needs-code (no session switching exists) |
| wire events | `session_snapshot_chunk` frames (fields `snapshotId` and `messages`), then `session_event` |

Merida attaches to ONE session at start: `PA_MERIDA_SESSION` if set and listed, else the first (`wiring.rs:97-138`). `SidebarView` shows a project forest, not sessions. There is no way to switch session in the running app. The stories below are the target. Only the first one can run today.

## Scenario: Start on the chosen session

`@needs-fixture`

Needs a stub fixture with two sessions and distinct snapshots (stubd has no per-session snapshot yet) and a runner step that sets `PA_MERIDA_SESSION`. The real daemon also works (`@real-daemon`).

* Given the daemon has sessions "alpha" and "beta"
* When merida starts with `PA_MERIDA_SESSION` set to the id of "beta"
* Then the transcript shows the messages of "beta" within 5s
* And the status ~"Connected" exists

## Scenario: Click a session in the sidebar

`@needs-code`

* Given merida is Connected to "alpha"
* When I click the tree_item "beta" in tree "sidebar"
* Then the transcript shows the messages of "beta" within 3s
* And the rows of "alpha" are gone
* And a message I send now goes to "beta"

## Scenario: Events of the old session are ignored

`@needs-code`

* Given I switched from "alpha" to "beta"
* When "alpha" emits a `message_start` event
* Then the transcript does not change

