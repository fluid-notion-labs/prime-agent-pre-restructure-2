# Feature: View Filter Selection & Commit

`@stub:idle`

**Status**: written
**Note**: Row names are `<label>, [current, ]group <group>`, so use substring match.

**Priority**: P2

## Background
* Given merida is attached to an idle session

## Scenario: Navigate and select view filter
* When I press Ctrl-P
* And I press Down
* And I press Enter
* Then no group "view-picker" is visible
* When I press Ctrl-P
* Then the list_item ~"Chat" in list "vp-results" exists within 2s
