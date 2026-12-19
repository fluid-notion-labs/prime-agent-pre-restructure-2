# Feature: Early Input Queuing

**Priority**: P3

## Background
* Given merida is attached to a busy session

## Scenario: Input queued while connecting
* When I press Ctrl-T
* Then the static_text "Connecting" exists within 2s
* And I type "early input"
* Then the textbox "Message" exists
