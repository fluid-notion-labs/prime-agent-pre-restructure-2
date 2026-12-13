//! Full-screen tasklist mode: tree of subagent tasks (left column) and
//! selected-task details (right column).  Pure view over a snapshot of
//! [`TaskItem`]s; no I/O here.

use gpui::prelude::*;
use gpui::{div, px, rgb, Context, Render, Role, SharedString, Styled, Window};

use crate::task_item::{TaskItem, TaskStatus};

// ── palette ──────────────────────────────────────────────────────────────────
const BG: u32 = 0x10_10_14;
const HEADER_BG: u32 = 0x16_16_1b;
const ROW_BG: u32 = 0x16_16_1b;
const ROW_SEL: u32 = 0x26_26_2e;
const TEXT: u32 = 0xd8_d8_df;
const TEXT_DIM: u32 = 0x9a_9a_a5;
const ACCENT: u32 = 0x4a_9a_df;
const WARN: u32 = 0xb0_5a_5a;
const MUTED: u32 = 0x6a_6a_75;
const OK: u32 = 0x3f_bf_6f;

/// Build the flat display order: roots first (no parent_id), then children
/// sorted under their parent, depth-first.  Items whose parent is unknown
/// are appended at the end.
fn display_order(items: &[TaskItem]) -> Vec<usize> {
    let mut result = Vec::with_capacity(items.len());
    let mut visited = vec![false; items.len()];

    // Roots first
    for (i, item) in items.iter().enumerate() {
        if item.parent_id.is_none() {
            result.push(i);
            visited[i] = true;
            // Children of this root
            for (j, child) in items.iter().enumerate() {
                if child.parent_id.as_deref() == Some(&item.id) {
                    result.push(j);
                    visited[j] = true;
                }
            }
        }
    }
    // Orphans (parent_id present but parent not in list)
    for (i, visited) in visited.iter().enumerate() {
        if !visited {
            result.push(i);
        }
    }
    result
}

/// Format duration in ms as a compact human string.
fn fmt_duration(ms: u64) -> String {
    if ms < 1_000 {
        format!("{ms}ms")
    } else if ms < 60_000 {
        format!("{:.1}s", ms as f64 / 1_000.0)
    } else {
        let mins = ms / 60_000;
        let secs = (ms % 60_000) / 1_000;
        format!("{mins}m{secs:02}s")
    }
}

/// Status color for the glyph.
fn status_color(status: TaskStatus) -> u32 {
    match status {
        TaskStatus::Running => ACCENT,
        TaskStatus::Completed => OK,
        TaskStatus::Error => WARN,
        TaskStatus::Cancelled | TaskStatus::Unknown => MUTED,
    }
}

/// Full-screen tasklist view entity.
pub struct TasksPanel {
    tasks: Vec<TaskItem>,
    /// Index into `display_order(tasks)`, not into `tasks` directly.
    selected: usize,
}

impl TasksPanel {
    /// New panel, starts with no tasks.
    #[must_use]
    pub fn new() -> Self {
        Self {
            tasks: Vec::new(),
            selected: 0,
        }
    }

    /// Replace the task list with a fresh snapshot.
    pub fn update_tasks(&mut self, tasks: Vec<TaskItem>) {
        let order = display_order(&tasks);
        // Clamp selection to valid range.
        if !order.is_empty() {
            self.selected = self.selected.min(order.len() - 1);
        } else {
            self.selected = 0;
        }
        self.tasks = tasks;
    }

    /// Move selection down.
    pub fn move_down(&mut self) {
        let order = display_order(&self.tasks);
        if !order.is_empty() {
            self.selected = (self.selected + 1).min(order.len() - 1);
        }
    }

    /// Move selection up.
    pub fn move_up(&mut self) {
        self.selected = self.selected.saturating_sub(1);
    }

    /// The currently selected task, if any.
    #[must_use]
    pub fn selected_task(&self) -> Option<&TaskItem> {
        let order = display_order(&self.tasks);
        order.get(self.selected).map(|&i| &self.tasks[i])
    }

    fn render_tree(&self, _cx: &mut Context<Self>) -> impl IntoElement {
        let order = display_order(&self.tasks);
        let mut rows = div()
            .id("task-list")
            .role(Role::List)
            .aria_label("Subagent tasks")
            .flex()
            .flex_col()
            .w(px(340.0))
            .h_full()
            .bg(rgb(BG));

        // Header
        let header = div()
            .px(px(12.0))
            .py(px(8.0))
            .bg(rgb(HEADER_BG))
            .text_color(rgb(TEXT_DIM))
            .child(format!("tasks ({})", self.tasks.len()));
        rows = rows.child(header);

        if self.tasks.is_empty() {
            return rows.child(
                div()
                    .px(px(12.0))
                    .py(px(8.0))
                    .text_color(rgb(MUTED))
                    .child("no subagent tasks"),
            );
        }

        for (display_idx, &task_idx) in order.iter().enumerate() {
            let task = &self.tasks[task_idx];
            let is_selected = display_idx == self.selected;
            let is_child = task.parent_id.is_some();
            let glyph = task.status.glyph();
            let glyph_color = status_color(task.status);

            let name: SharedString = task.name.clone().into();
            let duration: SharedString = fmt_duration(task.duration_ms).into();

            let indent = if is_child { px(24.0) } else { px(12.0) };
            let row_bg = if is_selected { ROW_SEL } else { ROW_BG };

            let status_str = match task.status {
                TaskStatus::Running => "running",
                TaskStatus::Completed => "completed",
                TaskStatus::Error => "error",
                TaskStatus::Cancelled => "cancelled",
                TaskStatus::Unknown => "unknown",
            };
            let row_aria = format!("{}: {}", task.name, status_str);
            let row = div()
                .id(format!("task-row-{display_idx}"))
                .role(Role::ListItem)
                .aria_label(row_aria)
                .flex()
                .items_center()
                .gap(px(6.0))
                .px(indent)
                .py(px(5.0))
                .bg(rgb(row_bg))
                // Non-colour-only focus indicator: 2 px left accent stripe when selected.
                .when(is_selected, |r| r.border_l_2().border_color(rgb(ACCENT)))
                .when(!is_selected, |r| r.border_l_2().border_color(rgb(0x00_00_00_u32)))
                .child(
                    div()
                        .text_color(rgb(glyph_color))
                        .child(SharedString::from(glyph)),
                )
                .child(
                    div()
                        .flex_1()
                        .min_w_0()
                        .text_color(rgb(TEXT))
                        .child(name),
                )
                .child(
                    div()
                        .text_color(rgb(TEXT_DIM))
                        .child(duration),
                );
            rows = rows.child(row);
        }
        rows
    }

    fn render_detail(&self, _cx: &mut Context<Self>) -> impl IntoElement {
        let detail = div()
            .flex()
            .flex_col()
            .flex_1()
            .min_w_0()
            .h_full()
            .p(px(16.0))
            .bg(rgb(BG));

        let Some(task) = self.selected_task() else {
            return detail.child(
                div()
                    .text_color(rgb(MUTED))
                    .child("select a task to see details"),
            );
        };

        let status_text = match task.status {
            TaskStatus::Running => "running",
            TaskStatus::Completed => "completed",
            TaskStatus::Error => "error",
            TaskStatus::Cancelled => "cancelled",
            TaskStatus::Unknown => "unknown",
        };
        let status_color_val = status_color(task.status);

        let name: SharedString = task.name.clone().into();
        let id: SharedString = task.id.clone().into();
        let duration: SharedString = fmt_duration(task.duration_ms).into();
        let status: SharedString = status_text.into();

        let mut d = detail
            .child(
                div()
                    .mb(px(12.0))
                    .text_color(rgb(TEXT))
                    .child(name),
            )
            .child(
                div()
                    .flex()
                    .gap(px(8.0))
                    .mb(px(8.0))
                    .child(div().text_color(rgb(status_color_val)).child(status))
                    .child(div().text_color(rgb(TEXT_DIM)).child(duration)),
            )
            .child(
                div()
                    .text_color(rgb(MUTED))
                    .mb(px(16.0))
                    .child(id),
            );

        if let Some(preview) = &task.answer_preview {
            let preview: SharedString = preview.clone().into();
            d = d
                .child(div().text_color(rgb(TEXT_DIM)).mb(px(4.0)).child("answer"))
                .child(
                    div()
                        .text_color(rgb(TEXT))
                        .mb(px(12.0))
                        .child(preview),
                );
        }

        if let Some(error) = &task.error {
            let error: SharedString = error.clone().into();
            d = d
                .child(div().text_color(rgb(WARN)).mb(px(4.0)).child("error"))
                .child(div().text_color(rgb(WARN)).child(error));
        }

        if let Some(parent_id) = &task.parent_id {
            let parent_id: SharedString = parent_id.clone().into();
            d = d
                .child(div().text_color(rgb(TEXT_DIM)).mt(px(12.0)).mb(px(4.0)).child("parent"))
                .child(div().text_color(rgb(MUTED)).child(parent_id));
        }

        d
    }
}

impl Default for TasksPanel {
    fn default() -> Self {
        Self::new()
    }
}

impl Render for TasksPanel {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let _ = window;
        div()
            .size_full()
            .flex()
            .bg(rgb(BG))
            .child(self.render_tree(cx))
            .child(
                div()
                    .w(px(1.0))
                    .h_full()
                    .bg(rgb(0x26_26_2e)),
            )
            .child(self.render_detail(cx))
    }
}
