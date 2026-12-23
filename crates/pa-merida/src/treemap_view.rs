//! 2D treemap view of a weighted tree: cells sized by weight, painted as
//! plain divs. The text [`TreeView`] stays on the left and is the source of
//! truth (selection, keyboard, accessibility tree); each visible cell is also
//! an accessibility node with its name, size and share. Layout is `treemap`.

use gpui::accesskit::Role;
use gpui::prelude::*;
use std::cell::Cell as Shared;
use std::rc::Rc;

use gpui::{canvas, div, px, rgb, ClickEvent, Context, Entity, Render, SharedString, Window};
use serde_json::{Map, Value};

use crate::theme;
use crate::tree_model::{subtree_weight, DataProvider, JsonProvider, NodeId};
use crate::tree_view::TreeView;
use crate::treemap::{layout_nested, neighbor, Algo, Cell, Dir, Options, Rect};

/// Plot sizes below this (pixels) are not laid out; the view shows no cells.
const MIN_SIDE: f32 = 40.0;
/// Most cells drawn; the rest fold into a `+N` cell.
pub const CELL_CAP: usize = 200;
/// Cells smaller than this (square pixels) fold into the `+N` cell.
const MIN_AREA: f64 = 600.0;
const DAMPEN: f64 = 0.5;
/// Most directory entries the demo dataset reads in total.
const ENTRY_BUDGET: usize = 3000;

const BG: u32 = theme::BG;
const TEXT: u32 = theme::TEXT;
const DIM: u32 = theme::DIM;
const ACCENT: u32 = theme::ACCENT;
const FOLDED: u32 = 0x2a_2a_30;
const PALETTE: [u32; 6] = [
    0x3a_5a_80, 0x4a_6a_50, 0x7a_5a_3a, 0x6a_4a_7a, 0x3a_7a_7a, 0x7a_4a_4a,
];

pub struct TreemapView {
    tree: Entity<TreeView>,
    /// Zoom stack: nodes drilled into, outermost first. Empty = the root.
    zoom: Vec<NodeId>,
    algo: Algo,
    dampened: bool,
    cells: Vec<Cell<NodeId>>,
    /// Plot size in pixels, written by the plot's prepaint, read by render.
    measured: Rc<Shared<(f32, f32)>>,
    /// Size the current `cells` were laid out for.
    laid_out: (f32, f32),
}

impl TreemapView {
    /// `value`: JSON whose leaf numbers are the weights (e.g. file sizes).
    pub fn new(title: &str, value: Value, cx: &mut Context<Self>) -> Self {
        let tree = cx
            .new(|cx| TreeView::with_provider(title, JsonProvider::with_number_weights(value), cx));
        cx.observe(&tree, |_, _, cx| cx.notify()).detach();
        let view = Self {
            tree,
            zoom: Vec::new(),
            algo: Algo::Squarify,
            dampened: false,
            cells: Vec::new(),
            measured: Rc::new(Shared::new((0.0, 0.0))),
            laid_out: (0.0, 0.0),
        };
        view
    }

    pub fn tree(&self) -> &Entity<TreeView> {
        &self.tree
    }

    pub fn cells(&self) -> &[Cell<NodeId>] {
        &self.cells
    }

    /// Plot size the cells were laid out for, and the bottom-right extent of the cells.
    pub fn state(&self) -> ((f32, f32), (f32, f32)) {
        let extent = self.cells.iter().fold((0.0f32, 0.0f32), |(x, y), c| {
            (
                x.max((c.rect.x + c.rect.w) as f32),
                y.max((c.rect.y + c.rect.h) as f32),
            )
        });
        (self.laid_out, extent)
    }

    /// Plot size the cells were laid out for (pixels).
    pub fn laid_out(&self) -> (f32, f32) {
        self.laid_out
    }

    pub fn algo(&self) -> Algo {
        self.algo
    }

    fn options(&self) -> Options {
        Options {
            algo: self.algo,
            inset: 0.0,
            dampen: if self.dampened { DAMPEN } else { 0.0 },
            min_area: MIN_AREA,
            max_cells: CELL_CAP,
            max_depth: 1,
        }
    }

    fn relayout(&mut self, cx: &Context<Self>) {
        let options = self.options();
        let provider = self.tree.read(cx).model().provider();
        let focus = self.zoom.last().copied().unwrap_or_else(|| provider.root());
        let mut kids = |n: &NodeId| -> Vec<(NodeId, u64)> {
            let count = provider.child_count(*n);
            provider
                .children(*n, 0..count)
                .into_iter()
                .map(|child| (child, subtree_weight(provider, child)))
                .collect()
        };
        let (w, h) = self.measured.get();
        self.laid_out = (w, h);
        self.cells = if w < MIN_SIDE || h < MIN_SIDE {
            Vec::new()
        } else {
            let area = Rect::new(0.0, 0.0, f64::from(w), f64::from(h));
            layout_nested(area, focus, &mut kids, &options)
        };
    }

    /// Relayout when the measured plot size differs from the laid-out one.
    fn follow_size(&mut self, cx: &mut Context<Self>) {
        if self.measured.get() != self.laid_out {
            self.relayout(cx);
            self.ensure_selection(cx);
        }
    }

    fn selected_id(&self, cx: &Context<Self>) -> NodeId {
        self.tree.read(cx).model().reference().id
    }

    fn select(&self, id: NodeId, cx: &mut Context<Self>) {
        self.tree.update(cx, |tree, cx| tree.select(id, cx));
    }

    /// Cell index of the tree selection, if it is a drawn cell.
    pub fn selected(&self, cx: &Context<Self>) -> Option<usize> {
        let id = self.selected_id(cx);
        self.cells.iter().position(|c| c.key == Some(id))
    }

    fn ensure_selection(&self, cx: &mut Context<Self>) {
        if self.selected(cx).is_none() {
            if let Some(id) = self.cells.iter().find_map(|c| c.key) {
                self.select(id, cx);
            }
        }
    }

    fn step(&self, dir: Dir, cx: &mut Context<Self>) {
        let items: Vec<&Cell<NodeId>> = self.cells.iter().filter(|c| c.key.is_some()).collect();
        let rects: Vec<Rect> = items.iter().map(|c| c.rect).collect();
        let from = self.selected_id(cx);
        let Some(at) = items.iter().position(|c| c.key == Some(from)) else {
            return self.ensure_selection(cx);
        };
        if let Some(id) = neighbor(&rects, at, dir).and_then(|j| items[j].key) {
            self.select(id, cx);
        }
    }

    fn drill_in(&mut self, cx: &mut Context<Self>) {
        let id = self.selected_id(cx);
        if self.selected(cx).is_some() && self.tree.read(cx).model().provider().child_count(id) > 0
        {
            self.zoom.push(id);
            self.relayout(cx);
            self.ensure_selection(cx);
        }
    }

    fn zoom_out(&mut self, cx: &mut Context<Self>) -> bool {
        let Some(from) = self.zoom.pop() else {
            return false;
        };
        self.relayout(cx);
        self.select(from, cx);
        true
    }

    /// Apply a key name (gpui key string). Returns whether it was handled.
    pub fn press(&mut self, key: &str, cx: &mut Context<Self>) -> bool {
        let handled = match key {
            "left" => self.step_with(Dir::Left, cx),
            "right" => self.step_with(Dir::Right, cx),
            "up" => self.step_with(Dir::Up, cx),
            "down" => self.step_with(Dir::Down, cx),
            "home" | "end" => {
                let mut ids = self.cells.iter().filter_map(|c| c.key);
                let id = if key == "home" {
                    ids.next()
                } else {
                    ids.last()
                };
                if let Some(id) = id {
                    self.select(id, cx);
                }
                true
            }
            "enter" => {
                self.drill_in(cx);
                true
            }
            "escape" | "backspace" => self.zoom_out(cx),
            "s" => {
                self.algo = match self.algo {
                    Algo::Squarify => Algo::SliceDice,
                    Algo::SliceDice => Algo::Squarify,
                };
                self.relayout(cx);
                true
            }
            "d" => {
                self.dampened = !self.dampened;
                self.relayout(cx);
                true
            }
            _ => false,
        };
        if handled {
            cx.notify();
        }
        handled
    }

    fn step_with(&mut self, dir: Dir, cx: &mut Context<Self>) -> bool {
        self.step(dir, cx);
        true
    }

    fn click(&mut self, index: usize, cx: &mut Context<Self>) {
        let Some(id) = self.cells[index].key else {
            return;
        };
        if self.selected_id(cx) == id {
            self.drill_in(cx);
        } else {
            self.select(id, cx);
        }
        cx.notify();
    }
}

/// 1234 -> "1.2K", 3_500_000 -> "3.5M"; small numbers as they are.
pub fn short_size(n: u64) -> String {
    match n {
        0..=999 => n.to_string(),
        1_000..=999_999 => format!("{:.1}K", n as f64 / 1e3),
        1_000_000..=999_999_999 => format!("{:.1}M", n as f64 / 1e6),
        _ => format!("{:.1}G", n as f64 / 1e9),
    }
}

impl Render for TreemapView {
    fn render(&mut self, _window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        self.follow_size(cx);
        let selected = self.selected(cx);
        let total: u64 = self
            .cells
            .iter()
            .fold(0u64, |s, c| s.saturating_add(c.weight));
        let tree = self.tree.read(cx);
        let provider = tree.model().provider();
        let focus = self.zoom.last().copied().unwrap_or_else(|| provider.root());
        let algo = match self.algo {
            Algo::Squarify => "squarified",
            Algo::SliceDice => "slice-dice",
        };
        let aria: SharedString = format!(
            "treemap {}: {} cells, {algo}",
            provider.path(focus),
            self.cells.len()
        )
        .into();
        let measured = self.measured.clone();
        let probe = canvas(
            move |bounds, window, _| {
                let size = (f32::from(bounds.size.width), f32::from(bounds.size.height));
                if measured.replace(size) != size {
                    window.refresh();
                }
            },
            |_, (), _, _| {},
        )
        .absolute()
        .size_full();
        let mut plot = div()
            .id("treemap-plot")
            .relative()
            .flex_1()
            .min_h_0()
            .min_w_0()
            .overflow_hidden()
            .m(px(4.0))
            .child(probe);
        for (i, cell) in self.cells.iter().enumerate() {
            let share = if total > 0 {
                cell.weight as f64 * 100.0 / total as f64
            } else {
                0.0
            };
            let size = short_size(cell.weight);
            let (name, fill, drillable) = match cell.key {
                Some(id) => {
                    let label = provider.node(id).label;
                    let name = label.split(": ").next().unwrap_or(&label).to_owned();
                    (
                        name,
                        PALETTE[i % PALETTE.len()],
                        provider.child_count(id) > 0,
                    )
                }
                None => (format!("+{}", cell.folded), FOLDED, false),
            };
            let aria_label = if cell.key.is_some() {
                format!("{name}, size {size}, {share:.1}%")
            } else {
                format!("{name} more, size {size}, {share:.1}%")
            };
            let r = cell.rect;
            let on = selected == Some(i);
            let text = if drillable {
                format!("{name} ▸")
            } else {
                name
            };
            let inner = div()
                .size_full()
                .overflow_hidden()
                .px(px(4.0))
                .py(px(2.0))
                .border_2()
                .border_color(rgb(if on { ACCENT } else { fill }))
                .bg(rgb(fill))
                .text_size(px(12.0))
                .text_color(rgb(TEXT))
                .child(div().whitespace_nowrap().child(SharedString::from(text)))
                .child(
                    div()
                        .whitespace_nowrap()
                        .text_color(rgb(DIM))
                        .child(SharedString::from(size)),
                );
            plot = plot.child(
                div()
                    .id(SharedString::from(format!("treemap-cell-{i}")))
                    .role(Role::ListItem)
                    .aria_label(SharedString::from(aria_label))
                    .aria_selected(on)
                    .absolute()
                    .left(px(r.x as f32))
                    .top(px(r.y as f32))
                    .w(px(r.w as f32))
                    .h(px(r.h as f32))
                    .overflow_hidden()
                    .p(px(1.0))
                    .when(cell.key.is_some(), |d| {
                        d.cursor_pointer().on_click(cx.listener(
                            move |this, _: &ClickEvent, _w, cx| {
                                this.click(i, cx);
                            },
                        ))
                    })
                    .child(inner),
            );
        }
        div()
            .id("treemap-view")
            .size_full()
            .min_w_0()
            .overflow_hidden()
            .flex()
            .flex_row()
            .bg(rgb(BG))
            .child(
                div()
                    .w(px(320.0))
                    .h_full()
                    .border_r_1()
                    .border_color(rgb(theme::BORDER))
                    .child(self.tree.clone()),
            )
            .child(
                div()
                    .id("treemap")
                    .role(Role::Group)
                    .aria_label(aria)
                    .flex_1()
                    .min_w_0()
                    .overflow_hidden()
                    .h_full()
                    .flex()
                    .flex_col()
                    .text_color(rgb(DIM))
                    .child(
                        div()
                            .px(px(10.0))
                            .py(px(5.0))
                            .border_b_1()
                            .border_color(rgb(theme::BORDER))
                            .text_size(px(11.0))
                            .text_color(rgb(DIM))
                            .child("arrows move · enter drills in · esc/backspace out · s: layout · d: dampen"),
                    )
                    .child(plot),
            )
    }
}

/// File sizes of the working directory, three levels deep: directories are
/// objects, files are their byte size. Reads at most `ENTRY_BUDGET` entries. Skips VCS and build dirs and symlinks.
pub fn demo_dir_sizes() -> Value {
    fn walk(dir: &std::path::Path, depth: usize, budget: &mut usize) -> Value {
        let mut names: Vec<_> = std::fs::read_dir(dir)
            .map(|rd| rd.filter_map(Result::ok).collect())
            .unwrap_or_default();
        names.sort_by_key(std::fs::DirEntry::file_name);
        let mut out = Map::new();
        for entry in names.into_iter().take(200) {
            if *budget == 0 {
                break;
            }
            *budget -= 1;
            let name = entry.file_name().to_string_lossy().into_owned();
            let Ok(kind) = entry.file_type() else {
                continue;
            };
            if kind.is_symlink()
                || matches!(
                    name.as_str(),
                    ".git" | "target" | "node_modules" | ".workspaces" | ".jj"
                )
            {
                continue;
            }
            if kind.is_dir() && depth > 0 {
                out.insert(name, walk(&entry.path(), depth - 1, budget));
            } else if kind.is_file() {
                let size = entry.metadata().map_or(0, |m| m.len());
                out.insert(name, Value::from(size));
            }
        }
        Value::Object(out)
    }
    walk(std::path::Path::new("."), 3, &mut { ENTRY_BUDGET })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn sizes_read_short() {
        assert_eq!(
            [0, 999, 1_234, 3_500_000, 7_000_000_000].map(short_size),
            ["0", "999", "1.2K", "3.5M", "7.0G"].map(str::to_owned)
        );
    }
}
