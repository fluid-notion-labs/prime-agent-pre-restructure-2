# Feature: PA_MERIDA_MODEL picks the session model at startup

`@stub:models`

**Status**: written

**Priority**: P1

**Note**: The daemon saves the pick as its default model, so it also applies to later sessions.

## Scenario: The env model is applied once after attach

* Given `PA_MERIDA_MODEL=anthropic/claude-sonnet-5-5` is set
* And merida is attached to an idle session
* Then the daemon receives a set_model command for "anthropic/claude-sonnet-5-5" within 3s

## Scenario: A refused env model shows an error and keeps the session

`@stub:models-unauth`

* Given `PA_MERIDA_MODEL=anthropic/claude-sonnet-5-5` is set
* And merida is attached to an idle session
* Then the alert ~"Model not changed" exists within 3s
