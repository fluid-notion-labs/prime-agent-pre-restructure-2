# Feature: Settings menu: open and close

| field | value |
|---|---|
| id | ACC-09 |
| priority | P2 |
| needs | any attached session |
| status | written (stub-runnable; headless tests `relay_click_opens_the_settings_menu` and `ctrl_comma_opens_the_settings_menu` cover open) |
| wire events | none |

The menu button is `button "Settings menu"` (name becomes `Settings menu, open` while open). Ctrl-comma toggles. The open menu is `menu "settings-menu"` with items Settings, Model, About. Enter or Escape closes it (`settings_menu.rs:79-80`). The items do nothing else today (suspect: no item handler read).

## Scenario: Open and close with the mouse

`@stub:idle`

* Given merida is attached to an idle session
* When I click the button "Settings menu"
* Then the menu "settings-menu" exists within 2s
* And the menu_item "Model" in menu "settings-menu" exists
* When I click the button "Settings menu, open"
* Then no menu "settings-menu" is visible

## Scenario: Open and close with the keyboard

`@stub:idle`

* When I press Ctrl-comma
* Then the menu "settings-menu" exists within 2s
* When I press Down
* And I press Enter
* Then no menu "settings-menu" is visible

## Scenario: Escape closes the menu

`@stub:idle`

* When I press Ctrl-comma
* And I press Escape
* Then no menu "settings-menu" is visible
* And the textbox "Message" exists

