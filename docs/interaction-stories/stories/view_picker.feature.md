# Feature: View Picker Open & Close

`@stub:idle`

**Status**: written

**Priority**: P2

## Background
* Given merida is attached to an idle session

## Scenario: Open view picker with Ctrl-P
* When I press Ctrl-P
* Then the group "view-picker" exists within 2s
* And the textbox "vp-query" exists

## Scenario: Close view picker with Escape
* When I press Ctrl-P
* And I press Escape
* Then no group "view-picker" is visible
