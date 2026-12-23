//! 2D spring-ball view of a tree: the text [`TreeView`] stays on the left and
//! owns keys and the accessibility tree; the graph on the right follows its
//! selection (the selected node is pinned at the centre). Painting only: the
//! layout is `spring_layout`, the graph `spring_graph`.

use gpui::accesskit::Role;
use gpui::prelude::*;
use gpui::{
    canvas, div, fill, point, px, rgb, size, Bounds, Context, Entity, Hsla, PathBuilder, Render,
    SharedString, Window,
};
use serde_json::Value;

use crate::spring_graph::{EdgeKind, Graph};
use crate::spring_layout::{Layout, NODE_RADIUS};
use crate::theme;
use crate::tree_view::TreeView;

/// Most nodes drawn; the rest collapse into a `+N` node.
pub const NODE_CAP: usize = 300;

const BG: u32 = theme::BG;
const DIM: u32 = theme::DIM;
const EDGE: u32 = 0x44_44_55;
const LINK: u32 = theme::LINK;
const NODE: u32 = 0x88_88_99;
const CLUSTER: u32 = 0xc0_80_40;
const ACCENT: u32 = theme::ACCENT;

pub struct SpringView {
    tree: Entity<TreeView>,
    graph: Graph,
    layout: Layout,
    selected: Option<usize>,
}

impl SpringView {
    pub fn new(title: &str, value: Value, cx: &mut Context<Self>) -> Self {
        let tree = cx.new(|cx| TreeView::new(title, value, cx));
        let graph = Graph::from_provider(tree.read(cx).model().provider(), NODE_CAP);
        let layout = Layout::new(&graph);
        cx.observe(&tree, |this, _, cx| {
            this.follow_selection(cx);
            cx.notify();
        })
        .detach();
        let mut view = Self { tree, graph, layout, selected: None };
        view.follow_selection(cx);
        view
    }

    pub fn tree(&self) -> &Entity<TreeView> {
        &self.tree
    }

    pub fn graph(&self) -> &Graph {
        &self.graph
    }

    pub fn layout(&self) -> &Layout {
        &self.layout
    }

    /// Graph node of the tree selection; `None` when it is not drawn.
    pub fn selected(&self) -> Option<usize> {
        self.selected
    }

    fn follow_selection(&mut self, cx: &Context<Self>) {
        let id = self.tree.read(cx).model().reference().id;
        let selected = self.graph.index_of(id);
        if selected != self.selected {
            self.selected = selected;
            self.layout.pin(selected);
        }
    }
}

impl Render for SpringView {
    fn render(&mut self, _window: &mut Window, _cx: &mut Context<Self>) -> impl IntoElement {
        let selected_label = self.selected.map_or("none", |i| self.graph.nodes[i].label.as_str());
        let aria: SharedString = format!(
            "spring graph: {} nodes, {} edges, selected {selected_label}",
            self.graph.nodes.len(),
            self.graph.edges.len()
        )
        .into();
        let positions = self.layout.positions().to_vec();
        let edges: Vec<(usize, usize, EdgeKind)> =
            self.graph.edges.iter().map(|e| (e.from, e.to, e.kind)).collect();
        let cluster = self.graph.cluster();
        let selected = self.selected;
        let plot = canvas(
            |_, _, _| (),
            move |bounds, (), window, _| {
                let extent = positions.iter().map(|p| p[0].hypot(p[1])).fold(1.0, f64::max);
                let half = f32::from(bounds.size.width.min(bounds.size.height)) as f64 / 2.0 - 14.0;
                let scale = (half / extent).clamp(0.05, 1.5);
                let centre = bounds.center();
                let at = |i: usize| {
                    point(
                        centre.x + px((positions[i][0] * scale) as f32),
                        centre.y + px((positions[i][1] * scale) as f32),
                    )
                };
                for (kind, color, width) in [(EdgeKind::Child, EDGE, 1.0), (EdgeKind::Link, LINK, 1.5)] {
                    let mut path = PathBuilder::stroke(px(width));
                    for &(from, to, _) in edges.iter().filter(|e| e.2 == kind) {
                        path.move_to(at(from));
                        path.line_to(at(to));
                    }
                    if let Ok(path) = path.build() {
                        window.paint_path(path, Hsla::from(rgb(color)));
                    }
                }
                let radius = px((NODE_RADIUS * scale) as f32);
                for i in 0..positions.len() {
                    let color = if selected == Some(i) {
                        ACCENT
                    } else if cluster == Some(i) {
                        CLUSTER
                    } else {
                        NODE
                    };
                    let c = at(i);
                    let rect = Bounds::new(c - point(radius, radius), size(radius * 2.0, radius * 2.0));
                    window.paint_quad(fill(rect, Hsla::from(rgb(color))).corner_radii(radius));
                }
            },
        )
        .size_full();
        div()
            .id("spring-view")
            .size_full()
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
                    .id("spring-graph")
                    .role(Role::Image)
                    .aria_label(aria)
                    .flex_1()
                    .h_full()
                    .text_color(rgb(DIM))
                    .child(plot),
            )
    }
}
