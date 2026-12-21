`@idle-session` `@stub:idle`

# Feature: Send a message while idle

**Status**: written

The basic happy path: user types a message and sends it. The daemon is idle (no turn in progress).

## Scenario: Message appears in transcript and daemon queues it

* Given merida is attached to an idle session
* When I click the textbox "Message"
* And I type "hello from idle"
* And I press Enter
* Then the list_item "hello from idle" in list "Transcript" exists within 2s
* And no alert is visible
* And the daemon receives a prompt command within 3s
