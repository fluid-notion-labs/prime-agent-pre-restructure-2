# Feature: View picker: filter and select

| field | value |
|---|---|
| id | ACC-07 |
| priority | P2 |
| needs | any attached session; transcript rows from a stub (user and assistant rows) |
| status | written (stub-runnable; headless test `ctrl_p_opens_the_view_picker_and_escape_closes_it` covers open and close) |
| wire events | `message_start` events to give the transcript rows (user and assistant) |

Ctrl-P opens `group "view-picker"` with `textbox "vp-query"` and `list "vp-results"`. Row names read `<label>, [current, ]group <group>`, for example `Chat, group Conversation` (`view_picker.rs:76-90`). Labels: All messages, Chat, User input, Assistant replies, Thinking, Tool calls, Bash, File edits, Python REPL, Tool errors, Protocol (raw), Compaction, Agent messages, Subagent progress, Usage / cost.

## Background

`@stub:history`

* Given merida is attached to a session whose transcript has one user row "hello" and one assistant row "hi back"

## Scenario: Open, filter, select

* When I press Ctrl-P
* Then the group "view-picker" exists within 2s
* And the textbox "vp-query" exists
* When I type "user"
* Then the list_item ~"User input" in list "vp-results" exists within 2s
* And the list_item ~"Bash" in list "vp-results" does not exist
* When I press Enter
* Then no group "view-picker" is visible
* And the list_item "hello" in list "Transcript" exists
* And the list_item "hi back" in list "Transcript" does not exist

## Scenario: Nothing matches

* When I press Ctrl-P
* And I type "zzzz"
* Then the list_item "No matching filters" in list "vp-results" exists

## Scenario: Escape closes without changing the filter

* When I press Ctrl-P
* And I press Escape
* Then no group "view-picker" is visible
* And the list_item "hi back" in list "Transcript" exists

## Scenario: The current filter is marked

* Given I selected "User input"
* When I press Ctrl-P
* Then the list_item ~"User input, current" in list "vp-results" exists

