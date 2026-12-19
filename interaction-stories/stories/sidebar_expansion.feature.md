# Feature: Project Sidebar Expansion

**Priority**: P3

## Background
* Given merida is attached to an idle session

## Scenario: Expand project folder in sidebar
* When I click the tree_item "prime-agent" in tree "sidebar"
* Then the tree_item "src" in tree "sidebar" exists within 2s
* When I click the tree_item "prime-agent" in tree "sidebar"
* Then no tree_item "src" in tree "sidebar" is visible
