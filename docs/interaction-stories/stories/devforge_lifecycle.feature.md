# Feature: Devforge panel lifecycle

`@needs-step`

The devforge panel is fed by a bridge to the devforge daemon. The story runner builds its panel with a dead seam and cannot inject devforge events or read the commands the panel queues. Each scenario here is covered by a headless test in `crates/pa-merida/tests/a11y_headless.rs` (named in the note), which injects `DevforgeEvent`s into the panel and reads `cmd_rx` from `dead_seam`. The runner reports these scenarios SKIPPED, never passed.

**Status**: needs-runner
**Source**: DF stories in `tmp/x/devforge-lifecycle-stories.md` (DF-03, DF-06, DF-07, DF-08, DF-10, DF-12). DF-12 is checked by every scenario that names a control by role and name.

**Priority**: P1

Node names: profile and job buttons are `button "<name>"`. Stop and reload are `button "stop"` and `button "reload"`. A service card is `group "service <name>"` and its state is the node description. The connection line is `status "<message>"`.

## Scenario: A connected snapshot lists profile, job and service controls

`@needs-step`

Test: `devforge_connected_snapshot_names_its_buttons_and_cards` (covers DF-03 and DF-12).

* Given the devforge daemon answers status with profile "run", job "build" and services "build" and "api"
* When the devforge panel receives the snapshot
* Then the button "run" exists
* And the button "build" exists
* And the button "stop" exists
* And the button "reload" exists
* And the group "service build" exists
* And the group "service api" exists

## Scenario: A stream transition updates the card state

`@needs-step`

Test: `devforge_transition_updates_the_card_state` (DF-06).

* Given the devforge panel is connected with service "build" in state idle
* When the daemon streams a transition of "build" from idle to compiling
* Then the group "service build" has the description "compiling"

## Scenario: Daemon death clears the live view

`@needs-step` `@known-bug`

Test: `devforge_gone_clears_cards_and_job_and_profile_buttons` (DF-07). RED today. Bugs B5 and B7: `Gone` only sets `connected=false` and the message, so the cards and the profile and job buttons stay (`devforge_panel.rs`, `apply`, `render`).

* Given the devforge panel is connected with services and jobs listed
* When the daemon stream closes
* Then the status "daemon stream closed" exists
* And no group "service build" is visible
* And no button "build" is visible
* And no button "run" is visible

## Scenario: A click after daemon death sends nothing and says so

`@needs-step` `@known-bug`

Test: `devforge_click_after_gone_sends_nothing_and_says_not_connected` (DF-08). RED today. Bug B8: the click queues a command into a channel nobody reads, and no notice is shown.

* Given the devforge daemon died
* When I click the button "build"
* Then the devforge panel queues no command
* And the status "not connected" exists

## Scenario: Stop queues stop-all and a new snapshot replaces the states

`@needs-step`

Test: `devforge_stop_queues_stop_all_and_a_new_snapshot_replaces_states` (DF-10).

* Given the devforge panel is connected with service "build" in state up
* When I click the button "stop"
* Then the devforge panel queues a stop-all command
* When the devforge panel receives a new snapshot with "build" idle
* Then the group "service build" has the description "idle"
