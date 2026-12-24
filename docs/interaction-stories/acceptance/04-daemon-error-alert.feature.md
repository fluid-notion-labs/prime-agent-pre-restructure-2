# Feature: A daemon error shows as an alert and Dismiss clears it

| field | value |
|---|---|
| id | ACC-04 |
| priority | P0 |
| needs | stub fixtures `turn-error` and `error-then-ok` (exist). For the real shape a NEW fixture `turn-error-real` is needed |
| status | written (stub shape); needs-code for the real daemon shape |
| wire events | `agent_start`, `turn_end` (stub: top-level `error` string; real: `message` + `toolResults`, no `error` field), `agent_end` |

When the model fails, the user sees an alert in the status bar and can dismiss it. The alert node is `alert "Error"` with a `button "Dismiss"` (`status_bar.rs:105-125`). Merida raises it only when `turn_end` has a top-level string field `error` (`wiring.rs:296-300`). The real daemon `turn_end` has no such field (`session_events.rs:139-144`), so on a real daemon the alert may never appear (suspect: where a real model failure is reported was not read).

## Scenario: The alert appears and the message row stays

`@stub:turn-error`

* Given merida is attached to an idle session
* When I click the textbox "Message"
* And I type "this will fail"
* And I press Enter
* Then the alert "Error" exists within 3s
* And the list_item "this will fail" in list "Transcript" exists
* And the label "Thinking" disappears within 3s

## Scenario: Dismiss clears the alert

`@stub:turn-error`

* Given merida is attached to an idle session
* When I click the textbox "Message"
* And I type "this will fail"
* And I press Enter
* Then the alert "Error" exists within 3s
* When I click the button "Dismiss"
* Then the alert "Error" disappears within 2s
* And the status bar shows the connection state again
* And the textbox "Message" exists

## Scenario: The user can retry after an error

`@stub:error-then-ok`

* Given merida is attached to an idle session
* When I click the textbox "Message"
* And I type "first try"
* And I press Enter
* Then the alert "Message could not be sent" exists within 3s
* When I click the button "Dismiss"
* Then the alert "Message could not be sent" disappears within 2s
* When I click the textbox "Message"
* And I type "second try"
* And I press Enter
* Then the list_item "second try" in list "Transcript" exists within 2s
* And no alert is visible

## Scenario: A real model failure shows the alert

`@real-daemon` `@needs-code`

* Given the daemon has no working model credentials
* When I send "hello"
* Then the alert exists within 10s
* And the label "Thinking" disappears within 10s

