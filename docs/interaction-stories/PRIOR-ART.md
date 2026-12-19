# Prior Art

> Research for the merida interaction-story language (2026-12-14).

---

## 1. Cucumber / Gherkin (`.feature` files)

**What it is.** Industry-standard BDD format: `Feature` / `Scenario` / `Given` / `When` / `Then`.
Step definitions are functions matched by regex; the `World` struct carries shared state.

**Rust crate: `cucumber` (cucumber-rs).** Fully async (tokio). Step macros `#[given]`, `#[when]`, `#[then]` with regex capture. Custom `Parser` trait: implement it to emit a `Stream<Item = gherkin::Feature>` from any source, including Markdown.

**What to borrow.** Given/When/Then verb model. Regex capture for inline arguments (role names, timeouts). `World` as the test-state container. The custom `Parser` hook to feed `.feature.md` files without forking the crate.

**What to skip.** `Scenario Outline` / `Examples` tables — overkill for UI stories. Hooks (`Before`/`After`) — replace with explicit `Given` setup steps.

---

## 2. Markdown with Gherkin (MDG, `.feature.md`)

**What it is.** A GFM superset defined by the cucumber/gherkin project (reference parser in Java/JS). Keywords are Markdown headers (`# Scenario`); steps are list items (`* Given …`). Files render as normal Markdown in GitHub and VS Code.

**cucumber-rs support.** Not yet. Open issue [#309](https://github.com/cucumber-rs/cucumber/issues/309), filed Nov 2023, still open.

**What to borrow.** The file format exactly. A thin pulldown-cmark parser can walk the AST (Heading → keyword, ListItem → step) and emit `gherkin::Feature` structs for the cucumber-rs custom `Parser` — no fork required.

**What to skip.** The MDG reference parser itself (Java/JS); implement only the subset we need.

---

## 3. Gauge (`.spec` / `.md`)

**What it is.** Language-agnostic spec runner. Steps are `* Step text` list items under `## Scenario` headers. Plain Markdown prose is ignored by the runner but stays in the doc.

**What to borrow.** The convention of separating prose context (non-executable) from steps (executable). Gauge's `.spec` format is essentially MDG without the Gherkin keywords — good evidence the pattern is proven.

**What to skip.** Gauge's plugin runner model — we target Rust directly.

---

## 4. egui_kittest / kittest / AccessKit

**What it is.** `kittest` is an AccessKit-based query library for Rust GUIs, merged into egui in Oct 2024 ([PR #5166](https://github.com/emilk/egui/pull/5166)). API: `harness.get_by_name("…")`, `harness.get_by_role(Role::Button)`, `node.click()`.

**Relevance.** Merida uses gpui + AccessKit but does not expose AT-SPI. `dev_relay` ships the AccessKit tree over HTTP. kittest's query model (`role + name`) is the right model; we cannot use kittest in-process, but its vocabulary is what we adopt.

**What to borrow.** Role + accessible-name as the canonical node locator. Role names from the AccessKit `Role` enum: `textbox`, `button`, `list_item`, `list`, `alert`, `static_text`, etc.

**What to skip.** In-process harness — not applicable; relay is out-of-process.

---

## 5. Testing Library (`getByRole`)

**What it is.** JS/TS DOM testing library. Queries: `getByRole(role, { name })`. Auto-waits for elements. Standard for React/Vue/Svelte testing.

**What to borrow.** The `role + name` locator syntax. The principle: prefer user-visible attributes over IDs. Retry-until-timeout semantics for `expect`.

---

## 6. Playwright

**What it is.** Browser E2E framework. Locators: `page.getByRole('button', { name: 'Sign in' })`. Auto-waits on every action.

**What to borrow.** The `within` scoping pattern (search inside a named container). Timeout argument on assertions. Fire-and-verify: act, then assert the effect.

---

## 7. VHS (`.tape`)

**What it is.** Charm's terminal recording DSL — `Type "hello"`, `Enter`, `Screenshot`. Declarative, line-oriented.

**What to borrow.** Input verb naming: `Type`, `Enter`, `Click`. Very readable as a manual checklist.

**What to skip.** Terminal-specific keys (tmux panes, etc.); no accessibility model.

---

## 8. Concordion

**What it is.** Living-documentation framework for Java. Specs written in HTML/Markdown; assertions are inline annotations.

**What to skip.** Annotation-in-prose model is too implicit for checklist use; Gherkin steps are clearer.

---

## Summary table

| Prior art | Borrow | Skip |
|---|---|---|
| Gherkin / cucumber-rs | Given/When/Then, regex steps, World, custom Parser | Scenario Outline, Before/After hooks |
| MDG `.feature.md` | File format, pulldown-cmark parse | Reference Java/JS parser |
| Gauge | Prose-as-context pattern | Plugin runner |
| egui_kittest | role + name locator vocabulary | In-process harness |
| Testing Library | role+name, retry-on-fail | JS DOM specifics |
| Playwright | `within` scoping, timeout on assert | Browser-specific actions |
| VHS | Input verb names | Terminal-only keys |
| Concordion | — | Inline annotation model |
