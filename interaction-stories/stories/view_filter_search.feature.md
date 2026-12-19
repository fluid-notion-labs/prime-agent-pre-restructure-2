# Feature: View Filter Query Search

**Priority**: P2

## Background
* Given merida is attached to an idle session

## Scenario: Type in view picker query filters results
* When I press Ctrl-P
* And I type "bash"
* Then the textbox "vp-query" exists
* And the list_item "bash" in list "vp-results" exists within 2s
