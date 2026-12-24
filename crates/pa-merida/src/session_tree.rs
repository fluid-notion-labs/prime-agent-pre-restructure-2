//! Session tree facet: a tree of top-level sessions, their subtasks and
//! bash commands. S0 ships mock/static data — the daemon session list is
//! not wired yet. The view renders a flat, indented row list with
//! expand/collapse; navigation state lives in [`crate::app_state::AppState`]
//! so the composer can route keys to it (same pattern as the view picker).

use gpui::prelude::*;
use gpui::{div, px, rgb, Context, Entity, Render, Role, SharedString, Window};

use crate::app_state::{AppMode, AppState};

// ── palette (matches tasks_panel) ────────────────────────────────────────────
const BG: u32 = 0x10_10_14;
const HEADER_BG: u32 = 0x16_16_1b;
const ROW_BG: u32 = 0x16_16_1b;
const ROW_SEL: u32 = 0x26_26_2e;
const TEXT: u32 = 0xd8_d8_df;
const TEXT_DIM: u32 = 0x9a_9a_a5;
const ACCENT: u32 = 0x4a_9a_df;
const MUTED: u32 = 0x6a_6a_75;
const OK: u32 = 0x3f_bf_6f;
const WARN: u32 = 0xb0_5a_5a;

/// Indent width per depth level.
const INDENT: f32 = 16.0;
/// Left padding for the first level.
const BASE_PAD: f32 = 12.0;

/// What kind of node this is in the session tree.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SessionNodeKind {
    /// A top-level session.
    Session,
    /// A subtask spawned by a session.
    Subtask,
    /// A bash command run by a session or subtask.
    Bash,
}

/// Run state of a node.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SessionNodeStatus {
    Running,
    Completed,
    Error,
}

/// One node of the mock session tree.
#[derive(Debug, Clone, Copy)]
pub struct SessionNode {
    pub id: &'static str,
    pub label: &'static str,
    pub kind: SessionNodeKind,
    pub status: SessionNodeStatus,
    pub children: &'static [SessionNode],
}

/// Mock session tree data for S0. Two top-level sessions, each with
/// subtasks; one subtask has a bash command.
pub const MOCK_SESSIONS: &[SessionNode] = &[
    SessionNode {
        id: "sess-main",
        label: "main session",
        kind: SessionNodeKind::Session,
        status: SessionNodeStatus::Running,
        children: &[
            SessionNode {
                id: "task-research",
                label: "research worker",
                kind: SessionNodeKind::Subtask,
                status: SessionNodeStatus::Running,
                children: &[SessionNode {
                    id: "bash-test",
                    label: "cargo test",
                    kind: SessionNodeKind::Bash,
                    status: SessionNodeStatus::Running,
                    children: &[],
                }],
            },
            SessionNode {
                id: "task-build",
                label: "build worker",
                kind: SessionNodeKind::Subtask,
                status: SessionNodeStatus::Completed,
                children: &[],
            },
        ],
    },
    SessionNode {
        id: "sess-scratch",
        label: "scratch session",
        kind: SessionNodeKind::Session,
        status: SessionNodeStatus::Completed,
        children: &[SessionNode {
            id: "task-explore",
            label: "explorer",
            kind: SessionNodeKind::Subtask,
            status: SessionNodeStatus::Running,
            children: &[],
        }],
    },
];

/// Node ids expanded at startup (the two top-level sessions).
pub const DEFAULT_EXPANDED: &[&str] = &["sess-main", "sess-scratch"];

/// One visible row of the flattened tree.
#[derive(Debug, Clone, Copy)]
pub struct FlatRow {
    pub node: &'static SessionNode,
    pub depth: usize,
}

/// Flatten the tree into visible rows, honouring the expanded-id set.
/// A node's children are shown only when its id is in `expanded`.
#[must_use]
pub fn flatten_sessions(nodes: &'static [SessionNode], expanded: &[String]) -> Vec<FlatRow> {
    let mut rows = Vec::new();
    fn walk(
        nodes: &'static [SessionNode],
        expanded: &[String],
        depth: usize,
        rows: &mut Vec<FlatRow>,
    ) {
        for node in nodes {
            rows.push(FlatRow { node, depth });
            let is_expanded = expanded.iter().any(|id| id == node.id);
            if is_expanded && !node.children.is_empty() {
                walk(node.children, expanded, depth + 1, rows);
            }
        }
    }
    walk(nodes, expanded, 0, &mut rows);
    rows
}

/// Glyph + colour for a node kind.
fn kind_glyph(kind: SessionNodeKind) -> (&'static str, u32) {
    match kind {
        SessionNodeKind::Session => ("S", ACCENT),
        SessionNodeKind::Subtask => ("t", TEXT_DIM),
        SessionNodeKind::Bash => ("$", OK),
    }
}

/// Colour for a node status.
fn status_color(status: SessionNodeStatus) -> u32 {
    match status {
        SessionNodeStatus::Running => ACCENT,
        SessionNodeStatus::Completed => OK,
        SessionNodeStatus::Error => WARN,
    }
}

/// Full-screen session tree view. Reads navigation state from [`AppState`]
/// and renders the mock tree.
pub struct SessionTreeView {
    state: Entity<AppState>,
}

impl SessionTreeView {
    /// New view over the shared state entity.
    #[must_use]
    pub fn new(state: Entity<AppState>) -> Self {
        Self { state }
    }
}

impl Render for SessionTreeView {
    fn render(&mut self, _window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let rows = self.state.read(cx).session_tree_rows();
        let selected = self.state.read(cx).session_tree_selected();

        let mut list = div()
            .id("session-tree")
            .role(Role::Tree)
            .aria_label("session tree")
            .flex()
            .flex_col()
            .w_full()
            .h_full()
            .bg(rgb(BG));

        // Header
        list = list.child(
            div()
                .px(px(12.0))
                .py(px(8.0))
                .bg(rgb(HEADER_BG))
                .text_color(rgb(TEXT_DIM))
                .child(format!("session tree ({} rows)", rows.len())),
        );

        if rows.is_empty() {
            return list.child(
                div()
                    .px(px(12.0))
                    .py(px(8.0))
                    .text_color(rgb(MUTED))
                    .child("no sessions"),
            );
        }

        for (idx, row) in rows.iter().enumerate() {
            let is_selected = idx == selected;
            let (glyph, glyph_color) = kind_glyph(row.node.kind);
            let s_color = status_color(row.node.status);
            let pad = BASE_PAD + INDENT * row.depth as f32;
            let row_bg = if is_selected { ROW_SEL } else { ROW_BG };
            let label: SharedString = row.node.label.into();
            let status_text: SharedString = match row.node.status {
                SessionNodeStatus::Running => "running".into(),
                SessionNodeStatus::Completed => "completed".into(),
                SessionNodeStatus::Error => "error".into(),
            };
            let aria = format!("{} ({})", row.node.label, row.node.id);

            list = list.child(
                div()
                    .id(format!("session-row-{idx}"))
                    .role(Role::TreeItem)
                    .aria_label(aria)
                    .flex()
                    .items_center()
                    .gap(px(6.0))
                    .pl(px(pad))
                    .py(px(5.0))
                    .bg(rgb(row_bg))
                    // Non-colour focus indicator: 2 px left accent stripe.
                    .when(is_selected, |r| r.border_l_2().border_color(rgb(ACCENT)))
                    .when(!is_selected, |r| {
                        r.border_l_2().border_color(rgb(0x00_00_00_u32))
                    })
                    .child(div().text_color(rgb(glyph_color)).child(glyph))
                    .child(div().flex_1().min_w_0().text_color(rgb(TEXT)).child(label))
                    .child(div().text_color(rgb(s_color)).child(status_text)),
            );
        }

        div()
            .size_full()
            .flex()
            .flex_col()
            .bg(rgb(BG))
            .id("session-tree-view")
            .role(Role::Group)
            .aria_label("session tree")
            .child(list)
    }
}

/// Convenience: the facet mode this view belongs to (used by the app wiring).
#[must_use]
pub fn session_tree_mode() -> AppMode {
    AppMode::SessionTree
}
