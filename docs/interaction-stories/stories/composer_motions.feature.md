# Feature: Composer Motions & Word Kill

`@stub:idle`

**Status**: written
**Note**: Keys Alt-Left, Alt-Backspace, Ctrl-Y are in composer.rs.

**Priority**: P3

## Background
* Given merida is attached to an idle session
* When I click the textbox "Message"
* And I type "hello world test"

## Scenario: Word motion and kill
* When I press Alt-Left
* And I press Alt-Backspace
* Then the textbox "Message" exists
* And I press Ctrl-Y
* Then the textbox "Message" exists
