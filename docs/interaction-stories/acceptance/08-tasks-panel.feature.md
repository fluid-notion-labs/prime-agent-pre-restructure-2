# Feature: Tasks panel: Ctrl-T

| field | value |
|---|---|
| id | ACC-08 |
| priority | P2 |
| needs | `PA_MERIDA_TASK_FIXTURE=crates/pa-merida/fixtures/tasks.json` (debug build) or a stub with `get_rlm_children` children |
| status | written (stub-runnable; headless test `ctrl_t_shows_and_hides_the_tasklist_group` covers toggle) |
| wire events | none for the toggle. The list comes from the `get_rlm_children` reply (`children[]` with `id`, `sessionName`, `status`, `durationMs`) |

Ctrl-T shows the tasks panel as `group "tasklist"` holding `list "tasklist"`. Header text is `tasks (<n>)`. With no children it says `no subagent tasks`. Rows are named by task name.

## Scenario: Toggle with Ctrl-T

`@stub:tasks-2`

* Given merida is attached to a session with two tasks "task-0" and "task-1"
* When I press Ctrl-T
* Then the group "tasklist" exists within 2s
* And the list_item "task-0" in list "tasklist" exists
* And the list_item "task-1" in list "tasklist" exists
* When I press Ctrl-T
* Then no group "tasklist" is visible

## Scenario: Escape returns to chat

`@stub:tasks-2`

* When I press Ctrl-T
* And I press Escape
* Then no group "tasklist" is visible
* And the textbox "Message" exists

## Scenario: Move the selection

`@stub:tasks-2` `@needs-step`

Needs a runner step that reads which row is selected; the a11y tree has no selected-row attribute asserted yet.

* When I press Ctrl-T
* And I press Down
* Then the second row is selected
* When I press Up
* Then the first row is selected

## Scenario: No tasks

`@stub:idle`

* Given merida is attached to a session with no tasks
* When I press Ctrl-T
* Then the group "tasklist" exists within 2s

