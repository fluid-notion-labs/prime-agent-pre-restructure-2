# Feature: Long transcript and scrolling

| field | value |
|---|---|
| id | ACC-10 |
| priority | P2 |
| needs | NEW stub fixture `long-history` with about 200 `message_start` events (or a snapshot chunk with 200 messages) |
| status | needs-runner (fixture); written |
| wire events | `session_snapshot_chunk` (`messages`) or `message_start` x N (both handled today) |

With many rows the transcript scrolls. PageUp/PageDown move by 300 px, Ctrl-Home and Ctrl-End jump to top and bottom (`composer.rs:209-285`). The scroll position is not asserted through the a11y tree yet, so the runner needs a way to read the scroll offset or the first visible row.

## Scenario: Scroll with the keyboard

`@stub:long-history`

* Given merida is attached to a session with 200 messages "message 1" to "message 200"
* When I press Ctrl-Home
* Then the list_item "message 1" in list "Transcript" is visible within 2s
* When I press Ctrl-End
* Then the list_item "message 200" in list "Transcript" is visible within 2s

## Scenario: PageUp moves the view up

`@stub:long-history` `@needs-step`

Needs a runner step that reads the scroll offset or the first visible row. The a11y tree lists all 200 rows whether or not they are on screen.

* Given merida is attached to a session with 200 messages "message 1" to "message 200"
* When I press Ctrl-End
* And I press PageUp
* Then the list_item "message 200" in list "Transcript" is not visible

## Scenario: A new row while scrolled up

`@needs-code`

No follow-the-bottom logic was found in the code (suspect). Target: when the user is at the bottom, a new row keeps the view at the bottom. When the user has scrolled up, the view stays where it is.

* Given I pressed Ctrl-End
* When a new message arrives
* Then the new row is visible within 2s

