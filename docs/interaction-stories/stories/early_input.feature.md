# Feature: Early Input Queuing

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
