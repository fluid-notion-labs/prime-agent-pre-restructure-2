# Feature: Transcript Keyboard Scroll

**Status**: written
**Note**: PageUp/PageDown scroll in composer.rs. Ctrl-Home and Ctrl-End are NOT bound to scrolling (suspect: no binding found), so those two steps are needs-code.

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
