# Feature: Chat conversation shapes

| field | value |
|---|---|
| id | ACC-12 |
| priority | P0 |
| needs | stub fixtures `reply-ok`, `reply-stream`, `reply-empty` |
| status | written (stub-runnable) |
| wire events | `message_start`, `message_update` with `assistantMessageEvent.text_delta`, `message_end`, `turn_end`, `agent_end` |

Beyond the single send and reply of ACC-02: two turns in a row, a reply that streams in several parts, and a reply with no text.

## Scenario: Two turns give two assistant rows

`@stub:reply-ok`

* Given merida is attached to an idle session
* When I click the textbox "Message"
* And I type "hello"
* And I press Enter
* Then the turn finishes
* When I click the textbox "Message"
* And I type "hello"
* And I press Enter
* Then exactly two list_item with description "assistant" exist in list "Transcript"
* And exactly two list_item with description "you" exist in list "Transcript"

## Scenario: A streamed reply is one row with the full text

`@stub:reply-stream`

* Given merida is attached to an idle session
* When I click the textbox "Message"
* And I type "stream me"
* And I press Enter
* Then the list_item "one two three four" in list "Transcript" exists within 5s
* And exactly one list_item with description "assistant" exists in list "Transcript"

## Scenario: An empty reply does not break the chat

`@stub:reply-empty`

* Given merida is attached to an idle session
* When I click the textbox "Message"
* And I type "ping"
* And I press Enter
* Then the turn finishes
* And exactly one list_item with description "assistant" exists in list "Transcript"
* And the textbox "Message" exists
