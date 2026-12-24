# Feature: Start merida and connect to the daemon

| field | value |
|---|---|
| id | ACC-01 |
| priority | P0 |
| needs | stub fixture `idle-session` (any fixture with one session; `error-then-ok` works today); real daemon also fine |
| status | written (stub-runnable; sidebar-sessions scenario is needs-code) |
| wire events | none (no session events needed). Uses the `list` and `attach` replies, then the `Tasks` and `Ready` UI updates |

The user starts merida. The status bar goes from Connecting to Connected, the build name is visible, and the sidebar is shown. The status bar node reads `Status: <state>, build: <name>` (the socket path is hidden from the bar per the S0 facets decision). Source builds show `build: dev`.

## Background

`@stub:error-then-ok`

* Given the daemon is running with one live session "stub session"
* And `PA_MERIDA_SLOW_ATTACH_MS=1500` is set (debug build) so Connecting can be seen

## Scenario: Status goes from Connecting to Connected

* When merida starts
* Then the label "Connecting" exists within 2s
* And the status ~"Status: Connecting, build: dev" exists
* And the label "Connected" exists within 5s
* And the label "Connecting" disappears within 2s
* And the status ~"Status: Connected, build: dev" exists
* And a tree snapshot is saved as "start-connected"

## Scenario: The build name is shown

* When merida starts
* Then the label "build: dev" exists within 2s

The release build shows the release build name instead of `dev` (`build_info.rs`). Not verified here: how the release name is stamped.

## Scenario: The sidebar and the chat are ready

* When merida is Connected
* Then the tree "sidebar" exists
* And the list "Transcript" exists
* And the textbox "Message" exists
* And no alert is visible

## Scenario: The sidebar lists the daemon sessions

`@needs-code`

Today `SidebarView` shows the local project forest (the seeded demo project "Merida 0.1" with Timeline modal, Sidebar polish, Docs pass), not daemon sessions (`project_tree.rs`, `main.rs`). This scenario is the target.

* When merida is Connected to a daemon with sessions "alpha" and "beta"
* Then the tree_item "alpha" in tree "sidebar" exists within 2s
* And the tree_item "beta" in tree "sidebar" exists

