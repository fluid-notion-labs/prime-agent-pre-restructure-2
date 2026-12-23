# Feature: Model chooser (Alt-M)

`@stub:models`

**Status**: written

**Priority**: P1

**Note**: The provider list comes from the daemon's `get_available_models`, so only signed-in providers show. Picking a model also saves it as the daemon's default model.

## Background
* Given merida is attached to an idle session

## Scenario: Alt-M opens the chooser with the daemon's providers
* When I press Alt-M
* Then the group "model-chooser" exists within 2s
* And the textbox "mc-query" exists
* And the list_item ~"anthropic, 2 models" exists within 2s
* And the list_item ~"local, 1 model" exists within 2s

## Scenario: Escape closes the chooser
* When I press Alt-M
* And I press Escape
* Then no group "model-chooser" is visible

## Scenario: Enter on a provider lists its models
* When I press Alt-M
* And I press Enter
* Then the label "Model · anthropic" exists within 2s
* And the list_item ~"Claude Opus 4.7" exists within 2s
* And no list_item ~"Llama" is visible

## Scenario: Searching picks a model across providers
* When I press Alt-M
* And I type "sonnet"
* And I press Enter
* Then the daemon receives a set_model command for "anthropic/claude-sonnet-5-5" within 3s
* And the label "Model: anthropic/claude-sonnet-5-5 · medium" exists within 3s
* And no group "model-chooser" is visible

## Scenario: A refused model keeps the current model and shows an error

`@stub:models-unauth`

* When I press Alt-M
* And I type "sonnet"
* And I press Enter
* Then the alert ~"Model not changed" exists within 3s
* And the label "Model: anthropic/claude-opus-4-7 · medium" exists within 3s
