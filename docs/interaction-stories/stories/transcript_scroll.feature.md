# Feature: Transcript Keyboard Scroll

`@stub:idle`

**Status**: written
**Note**: PageUp/PageDown and Ctrl-Home/Ctrl-End are bound in `composer.rs` (about lines 209-285). These steps only check that the list still exists. Whether the view moved is not asserted yet.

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
