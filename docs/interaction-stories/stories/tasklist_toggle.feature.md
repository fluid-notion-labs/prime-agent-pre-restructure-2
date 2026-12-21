# Feature: Tasklist Full-Screen Toggle

`@stub:idle`

**Status**: written

**Priority**: P2

## Background
* Given merida is attached to an idle session

## Scenario: Toggle tasklist with Ctrl-T
* When I press Ctrl-T
* Then the group "tasklist" exists within 2s
* When I press Ctrl-T
* Then no group "tasklist" is visible
