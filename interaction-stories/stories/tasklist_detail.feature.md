# Feature: Tasklist Detail Inspection

**Priority**: P2

## Background
* Given merida is attached to an idle session

## Scenario: Navigate tasklist with Up/Down
* When I press Ctrl-T
* And I press Down
* Then the list_item "task-1" in list "tasklist" exists within 2s
* And I press Up
* Then the list_item "task-0" in list "tasklist" exists within 2s
