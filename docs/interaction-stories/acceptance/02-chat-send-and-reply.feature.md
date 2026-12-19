# Feature: Chat: send a message and get a streamed reply

| field | value |
|---|---|
| id | ACC-02 |
| priority | P0 |
| needs | NEW stub fixture `reply-ok` (does not exist yet); real daemon with a model also fine. Needs a code fix: `TranscriptModel::apply_event` ignores `message_update` and `message_end` |
| status | needs-code (and needs-runner for the stub fixture) |
| wire events | `agent_start`, `message_start` (user), `message_start` (assistant, empty), `message_update` x2 (`assistantMessageEvent.type=text_delta`), `message_end` (assistant), `turn_end`, `agent_end` |

The main product path. The user types, sends, sees their own row at once, then sees the assistant reply grow, then the turn ends and the composer is ready again. This story is expected to FAIL today: `transcript.rs:82-110` handles `message_start`, `message`, `message_delta`, `text_delta` but not the real `message_update` or `message_end`.

## Background

`@stub:reply-ok`

* Given merida is attached to an idle session
* And the fixture `reply-ok` plays these events after the daemon accepts a `prompt`:
  `agent_start`, then `message_start` with a user message "hello", then `message_start` with an empty assistant message, then `message_update` with delta "hi ", then `message_update` with delta "back", then `message_end` with the assistant message "hi back", then `turn_end`, then `agent_end`

## Scenario: Send, stream, finish

* When I click the textbox "Message"
* And I type "hello"
* And I press Enter
* Then the list_item "hello" in list "Transcript" exists within 2s
* And the textbox "Message" is empty
* And the daemon receives a prompt command within 3s
* And the label "Thinking" exists within 2s
* And the list_item "hi back" in list "Transcript" exists within 5s
* And the label "Thinking" disappears within 5s
* And no alert is visible

## Scenario: The reply is one row, not many

Streaming must update one assistant row. It must not add one row per update, and must not leave an empty assistant row behind.

* When the turn above has finished
* Then exactly one list_item with description "assistant" exists in list "Transcript"
* And exactly one list_item "hello" exists in list "Transcript"

## Scenario: The composer is ready again

* When the turn above has finished
* And I click the textbox "Message"
* And I type "again"
* And I press Enter
* Then the list_item "again" in list "Transcript" exists within 2s
* And the daemon receives a second prompt command within 3s

