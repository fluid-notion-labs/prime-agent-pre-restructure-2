# Feature: View Filter Query Search

`@stub:idle`

**Status**: written
**Note**: Typing into vp-query: confirm the filter narrows rows. Row names are `<label>, [current, ]group <group>`, so use substring match `~"Bash"`.

**Priority**: P2

## Background
* Given merida is attached to an idle session

## Scenario: Type in view picker query filters results
* When I press Ctrl-P
* And I type "bash"
* Then the textbox "vp-query" exists
* And the list_item ~"Bash" in list "vp-results" exists within 2s
