# Feature: Chat while the agent is busy

| field | value |
|---|---|
| id | ACC-03 |
| priority | P0 |
| needs | stub fixtures `busy-reject` (exists) and a NEW fixture `busy-queue` (agent_start after attach, prompt accepted) |
| status | written for reject; needs-runner for queue (new fixture) |
| wire events | `agent_start`, `agent_end`; command reply `{"success":false,"error":"Agent is already processing."}` for the reject case |

While a turn runs, merida shows `Thinking` (`status_bar.rs:84`). A send during a turn is either queued by the daemon (release builds always ask to queue: `wiring.rs:236-240`) or rejected (debug build with `PA_MERIDA_REJECT_BUSY=1`). The user must always see which one happened.

## Scenario: A busy turn shows Thinking

`@stub:busy-queue`

* Given merida is attached to a session where `agent_start` has arrived and `agent_end` has not
* Then the label "Thinking" exists within 2s

## Scenario: A message sent while busy is queued

`@stub:busy-queue`

* Given merida is attached to a busy session
* When I click the textbox "Message"
* And I type "second message"
* And I press Enter
* Then the list_item "second message" in list "Transcript" exists within 2s
* And no alert is visible
* And the daemon receives a prompt command with `queueIfBusy` true within 3s
* And the label "Thinking" exists

## Scenario: A rejected message shows an alert

`@stub:busy-reject`

The stub rejects the first prompt with `success:false`, so the debug seam `PA_MERIDA_REJECT_BUSY=1` is not needed here.

* Given merida is attached to a busy session
* When I click the textbox "Message"
* And I type "rejected message"
* And I press Enter
* Then the alert "Message could not be sent" exists within 3s
* And the button "Dismiss" exists

## Scenario: After a rejected send the busy mark is correct

`@needs-code`

After a failed send the agent is not running a turn from this message. `wiring.rs:231` sets Busy(true) on every send and the failure path (`wiring.rs:243`) only sends the error, so `Thinking` may stay on (suspect, not run).

* Given the previous scenario ended with the alert
* When I click the button "Dismiss"
* Then the alert "Message could not be sent" disappears within 2s
* And the label "Thinking" disappears within 2s

