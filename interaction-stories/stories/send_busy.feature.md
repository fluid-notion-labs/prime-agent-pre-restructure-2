`@busy-session`

# Feature: Send a message while the agent is busy

Motivating bug: a message sent during a mid-turn is silently dropped
(daemon replies `success:false`; merida did not surface it).
The story must catch both failure modes.

## Background

* Given merida is attached to a busy session

## Scenario: Message is queued and shown while agent is mid-turn

* When I click the textbox "Message"
* And I type "second message"
* And I press Enter
* Then the list_item "second message" in list "Transcript" exists within 2s
* And no alert is visible
* And the daemon receives a prompt_queued event within 3s

## Scenario: Error is surfaced when daemon rejects the message

Covers the case where the daemon returns `success:false` and merida must
show an alert rather than silently dropping the message.

* When I click the textbox "Message"
* And I type "rejected message"
* And I press Enter
* And the daemon did not receive a prompt_queued event
* Then the alert "Message could not be sent" exists within 3s
