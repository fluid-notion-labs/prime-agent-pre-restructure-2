# Feature: Diagram Open & Click-to-Reference

`@stub:diagram`

**Status**: draft (view not wired into the transcript yet; covered by unit tests in `diagram.rs`)

**Priority**: P2

## Background
* Given merida is attached to an idle session

## Scenario: A diagram block renders and a node click references it
* When the daemon sends a tool result with a fenced diagram block of three nodes
* Then the group "diagram" exists within 2s
* When I click the node "c"
* Then the textbox "composer" contains "c"
