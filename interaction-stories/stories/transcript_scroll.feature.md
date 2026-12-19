# Feature: Transcript Keyboard Scroll

**Priority**: P3

## Background
* Given merida is attached to an idle session

## Scenario: Scroll transcript with PageUp/PageDown
* When I press PageDown
* Then the list "Transcript" exists within 2s
* And I press PageUp
* Then the list "Transcript" exists within 2s
* When I press Ctrl-End
* Then the list "Transcript" exists within 2s
* When I press Ctrl-Home
* Then the list "Transcript" exists within 2s
