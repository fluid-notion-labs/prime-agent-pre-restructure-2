# Feature: The status bar shows the session model

`@stub:models`

**Status**: written

**Priority**: P1

## Scenario: The model and thinking level show after attach
* Given merida is attached to an idle session
* Then the label "Model: anthropic/claude-opus-4-7 · medium" exists within 3s

## Scenario: The label follows PA_MERIDA_MODEL

* Given `PA_MERIDA_MODEL=anthropic/claude-sonnet-5-5` is set
* And merida is attached to an idle session
* Then the label "Model: anthropic/claude-sonnet-5-5 · medium" exists within 3s
