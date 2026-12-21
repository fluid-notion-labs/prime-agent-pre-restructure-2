# Feature: Settings Menu Keyboard Flow

`@stub:idle`

**Status**: written
**Note**: Menu items today: Settings, Model, About. Enter closes the menu.

**Priority**: P2

## Background
* Given merida is attached to an idle session

## Scenario: Open settings with Ctrl-comma and navigate
* When I press Ctrl-comma
* Then the menu "settings-menu" exists within 2s
* And I press Down
* Then the menu_item "Model" in menu "settings-menu" exists within 2s
* And I press Enter
* Then no menu "settings-menu" is visible
