`@offline` `@stub:turn-error`

# Feature: Send error is shown when the daemon cannot reach the model

**Status**: written
**Note**: Stub fixtures `turn-error` and `error-then-ok` cover this. The stub turn_end carries a top-level `error` string; the real daemon turn_end does not (see acceptance/README.md).

When the network is unavailable the daemon must reply with an error event, and merida must surface it as a visible alert — not a silent failure.

## Scenario: Error alert appears after failed send

* Given merida is attached to an idle session
* When I click the textbox "Message"
* And I type "this will fail"
* And I press Enter
* Then the daemon receives a prompt command within 3s
* And the transcript receives a turn_end event with an error within 10s
* And the alert "Error" exists within 3s
* And the list_item "this will fail" in list "Transcript" exists

## Scenario: User can retry after error

After dismissing the error the composer must be usable again.

* Given merida is attached to an idle session
* When I click the textbox "Message"
* And I type "this will fail"
* And I press Enter
* And the transcript receives a turn_end event with an error within 10s
* When I click the button "Dismiss"
* Then the alert "Error" disappears within 2s
* And the textbox "Message" exists
