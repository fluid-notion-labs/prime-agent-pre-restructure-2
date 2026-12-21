# Feature: Daemon not running or wrong socket

| field | value |
|---|---|
| id | ACC-05 |
| priority | P1 |
| needs | no daemon (nonexistent socket path); a daemon on a non-default socket for the wrong-socket scenario; a daemon with zero live sessions for scenario 3 |
| status | written; needs-runner (only a wiring unit test covers it today: `wiring.rs` `run_reports_disconnected_when_every_connect_attempt_fails`) |
| wire events | none |

Merida tries to connect 3 times (1 s then 2 s apart, `wiring.rs:19-21`), then shows Disconnected. It does not retry again after that. The user sees the status text and the socket path, and there is no alert.

## Scenario: No daemon is running

`@no-daemon`

* Given no daemon listens on the default socket
* When merida starts
* Then the label "Connecting" exists within 2s
* And the label "Disconnected" exists within 10s
* And the status ~"Status: Disconnected" exists
* And the status bar shows the socket path it tried
* And no alert is visible

## Scenario: Typing while Disconnected does not crash

`@no-daemon`

* Given merida is Disconnected
* When I click the textbox "Message"
* And I type "anyone there"
* And I press Enter
* Then the list_item "anyone there" in list "Transcript" exists
* And merida is still running

The local echo row is shown even though nothing can be sent (`composer.rs:56-67`). No alert is raised for a disconnected send (suspect: the outbox is never drained). Decide whether that is wanted.

## Scenario: The daemon runs but has no live session

`@needs-code`

`wiring.rs:65-67` returns when no session can be attached, and the status stays Connecting (no Disconnected, no alert).

* Given a daemon is running with zero live sessions
* When merida starts
* Then the label "Disconnected" or an alert naming the problem exists within 10s

## Scenario: The daemon is on a different socket

`@needs-code`

`main.rs:43` calls `default_daemon_socket_path()` and ignores `PRIME_AGENT_DAEMON_SOCKET` and any flag (suspect, scout finding).

* Given a daemon listens on a socket named by `PRIME_AGENT_DAEMON_SOCKET`
* When merida starts with that variable set
* Then the label "Connected" exists within 10s

## Scenario: The daemon stops while merida is open

`@stub:daemon-closing`

* Given merida is Connected
* When the daemon sends `daemon_closing` or closes the socket
* Then the label "Disconnected" exists within 5s

