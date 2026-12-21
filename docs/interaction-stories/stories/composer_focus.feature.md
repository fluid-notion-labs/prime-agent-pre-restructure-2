`@idle-session` `@stub:idle`

# Feature: Click the composer to focus it

**Status**: written

Keyboard input requires the composer textbox to have focus. Clicking it must move focus to the textbox, not to a surrounding container.

## Scenario: Textbox receives focus after click

* Given merida is attached to an idle session
* When I click the textbox "Message"
* Then the textbox "Message" exists
* And a tree snapshot is saved as "composer-focused"

## Scenario: Typing is received after click

* Given merida is attached to an idle session
* When I click the textbox "Message"
* And I type "typed after click"
* Then the textbox "Message" exists
