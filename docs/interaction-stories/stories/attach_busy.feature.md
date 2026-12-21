`@busy-session` `@stub:busy-queue`

# Feature: Attach merida to a session that is already mid-turn

**Status**: written
**Note**: Attach to a mid-turn session. Needs a stub fixture that holds a turn open after attach (none today; busy-reject only rejects prompts).

When the user opens merida and the connected session is already running a turn, the UI must reflect the busy state immediately — no spinner-less blank.

## Scenario: Busy indicator is visible on attach

* Given merida is attached to a busy session
* Then the label "Thinking" exists within 3s
* And the textbox "Message" exists

## Scenario: Transcript shows existing history on attach

Existing messages from before the attach must be loaded.

* Given merida is attached to a busy session
* Then the list "Transcript" exists within 2s
* And a tree snapshot is saved as "attach-busy-initial"
