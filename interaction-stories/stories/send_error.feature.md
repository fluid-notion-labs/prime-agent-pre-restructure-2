`@offline`

# Feature: Send error is shown when the daemon cannot reach the model

When the network is unavailable the daemon must reply with an error event,
and merida must surface it as a visible alert — not a silent failure.

## Scenario: Error alert appears after failed send

* Given merida is attached to an idle session
* When I click the textbox "Message"
* And I type "this will fail"
* And I press Enter
* Then the daemon receives a turn_started event within 3s
* And the daemon receives a prompt_error event within 10s
* And the alert "Error" exists within 3s
* And the list_item "this will fail" in list "Transcript" exists

## Scenario: User can retry after error

After dismissing the error the composer must be usable again.

* Given merida is attached to an idle session
* When I click the textbox "Message"
* And I type "this will fail"
* And I press Enter
* And the daemon receives a prompt_error event within 10s
* When I click the button "Dismiss"
* Then the alert "Error" disappears within 2s
* And the textbox "Message" exists
