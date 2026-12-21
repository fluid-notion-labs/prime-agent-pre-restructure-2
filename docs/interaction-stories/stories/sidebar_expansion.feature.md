# Feature: Project Sidebar Expansion

`@needs-step`

The runner builds the sidebar with an empty forest. Needs a runner step that seeds a project forest with "prime-agent" and "src".

**Status**: out-of-scope-in-this-stack
**Note**: SidebarView shows the chronicle demo project (Merida 0.1, Timeline modal, Sidebar polish, Docs pass). It has no `prime-agent` or `src` rows and the rows have no a11y role or name. Rewrite when the sidebar shows real projects.

**Priority**: P3

## Background
* Given merida is attached to an idle session

## Scenario: Expand project folder in sidebar
* When I click the tree_item "prime-agent" in tree "sidebar"
* Then the tree_item "src" in tree "sidebar" exists within 2s
* When I click the tree_item "prime-agent" in tree "sidebar"
* Then no tree_item "src" in tree "sidebar" is visible
