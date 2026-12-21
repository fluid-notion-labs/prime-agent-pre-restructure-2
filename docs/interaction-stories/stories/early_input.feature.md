# Feature: Early Input Queuing

`@needs-step`

Needs `PA_MERIDA_SLOW_ATTACH_MS` so that Connecting is visible, and a runner step that types before Connected. The Given and Then lines contradict each other today (attached vs Connecting) and must be rewritten with the new step.

**Status**: written
**Note**: Hint text while loading is `loading, tasklist queued` / `loading, view picker queued`.

**Priority**: P3

## Background
* Given merida is attached to a busy session

## Scenario: Input queued while connecting
* When I press Ctrl-T
* Then the label "Connecting" exists within 2s
* And I type "early input"
* Then the textbox "Message" exists
