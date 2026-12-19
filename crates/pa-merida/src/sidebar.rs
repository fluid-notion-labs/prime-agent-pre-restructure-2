//! Project sidebar: the chronicle-backed forest rendered with the gpui-kit
//! Tree family, docked on the left of the window.
//!
//! Tree behavior (expansion, selection, click-to-toggle, keyboard
//! navigation, virtualized scrolling) comes from [`gpui_kit::base::TreeState`]
//! behind the component [`tree`] wrapper; this view owns only the project
//! data mapping and the row presentation (indent, chevron, name, status,
//! stage chip). The gpui-kit `Sidebar` component is a navigation-menu panel
//! (label-keyed active-nav semantics), so the Tree family is the right
//! component for a domain-keyed project forest.

use std::collections::HashMap;
use std::rc::Rc;

use anyhow::Result;
use chronicle_tree::Stage;
use gpui::{
    div, prelude::*, px, rgb, rgba, Context, Div, Entity, Role, SharedString, Styled, Window,
};
use gpui_kit::assets::IconName;
use gpui_kit::base::{TreeEntry, TreeItem, TreeState};
use gpui_kit::component::list::ListItem;
use gpui_kit::component::tree::tree;
use gpui_kit::component::{ActiveTheme, Icon, StyledExt};

use crate::project_tree::{ProjectNode, ProjectSource};

/// Panel background, matching the status bar surface.
const PANEL_BG: u32 = 0x16_16_1b;
/// Secondary text, matching the status bar.
const TEXT_DIM: u32 = 0x9a_9a_a5;
/// Sidebar width in px.
const SIDEBAR_WIDTH: f32 = 240.0;

/// Row metadata the item renderer looks up by node id: everything the status
/// text and stage chip need, without entangling the render closure with the
/// chronicle store.
#[derive(Debug, Clone)]
struct RowMeta {
    stage: Stage,
    status: String,
}

/// Left panel view: the project forest as an expandable tree.
pub struct SidebarView {
    tree: Entity<TreeState>,
    rows: Rc<HashMap<SharedString, RowMeta>>,
}

impl SidebarView {
    /// Build the sidebar from any project source.
    ///
    /// # Errors
    /// Returns an error when the source cannot produce its forest.
    pub fn new(source: &dyn ProjectSource, cx: &mut Context<Self>) -> Result<Self> {
        let forest = source.forest()?;
        Ok(Self::from_forest(&forest, cx))
    }

    /// Build the sidebar from an already-read forest; roots start expanded,
    /// deeper nodes collapsed.
    #[must_use]
    pub fn from_forest(forest: &[ProjectNode], cx: &mut Context<Self>) -> Self {
        let mut rows = HashMap::new();
        let items = forest
            .iter()
            .map(|node| tree_item(node, &mut rows, true))
            .collect::<Vec<TreeItem>>();
        let tree = cx.new(|cx| TreeState::new(cx).items(items));
        Self {
            tree,
            rows: Rc::new(rows),
        }
    }

    /// The underlying tree state, for selection or reveal from the outside.
    #[must_use]
    pub fn tree(&self) -> &Entity<TreeState> {
        &self.tree
    }
}

impl Render for SidebarView {
    fn render(&mut self, _window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let rows = self.rows.clone();
        div()
            .h_full()
            .w(px(SIDEBAR_WIDTH))
            .flex_shrink_0()
            .v_flex()
            .bg(rgb(PANEL_BG))
            .border_r_1()
            .border_color(cx.theme().border)
            .text_size(px(12.0))
            .id("sidebar")
            .role(Role::Tree)
            .aria_label("sidebar")
            .child(
                div()
                    .px_3()
                    .pt_3()
                    .pb_2()
                    .text_xs()
                    .text_color(rgb(TEXT_DIM))
                    .child("PROJECTS"),
            )
            .child(tree(
                &self.tree,
                move |_ix, entry, _selected, _window, _cx| render_row(entry, &rows),
            ))
    }
}

/// Map one project node onto a kit tree item, collecting the chip metadata
/// the row renderer needs into `rows`.
fn tree_item(
    node: &ProjectNode,
    rows: &mut HashMap<SharedString, RowMeta>,
    expanded: bool,
) -> TreeItem {
    rows.insert(
        node.id.clone().into(),
        RowMeta {
            stage: node.stage,
            status: node.status.clone(),
        },
    );
    let mut item = TreeItem::new(node.id.clone(), node.name.clone());
    for child in &node.children {
        item = item.child(tree_item(child, rows, false));
    }
    item.expanded(expanded)
}

/// Render one tree row: indent, folder chevron, name, optional status text,
/// and a trailing stage chip.
fn render_row(entry: &TreeEntry, rows: &HashMap<SharedString, RowMeta>) -> ListItem {
    let item = entry.item();
    let meta = rows.get(&item.id);

    // u16 -> f32 is lossless; depth is a small nesting count.
    let indent = 8.0 + f32::from(u16::try_from(entry.depth()).unwrap_or_default()) * 14.0;
    let mut row = ListItem::new(item.id.clone())
        .accessibility_label(item.label.clone())
        .pl(px(indent))
        .child(chevron_slot(entry));

    if let Some(meta) = meta.filter(|row| row.status != "open") {
        row = row.child(
            div()
                .pl_1()
                .truncate()
                .text_color(rgb(TEXT_DIM))
                .child(meta.status.clone()),
        );
    }

    row.child(div().flex_grow(1.0))
        .child(stage_chip(meta.map_or(Stage::Idea, |row| row.stage)))
}

/// Chevron for folders, fixed-width placeholder for leaves, so names align.
fn chevron_slot(entry: &TreeEntry) -> Div {
    let name = if entry.is_folder() && entry.is_expanded() {
        Some(IconName::ChevronDown)
    } else if entry.is_folder() {
        Some(IconName::ChevronRight)
    } else {
        None
    };
    match name {
        Some(icon) => div()
            .w(px(14.0))
            .flex_shrink_0()
            .child(Icon::new(icon).size_3().text_color(rgb(TEXT_DIM))),
        None => div().w(px(14.0)).flex_shrink_0(),
    }
}

/// The stage's chip: stage label on a soft tint of the stage color.
fn stage_chip(stage: Stage) -> impl IntoElement {
    div()
        .px_1()
        .rounded_sm()
        .text_size(px(9.0))
        .bg(rgba(chip_bg(stage)))
        .text_color(rgb(stage_color(stage)))
        .child(stage.as_str())
}

/// Chip text color per stage, muted to match the dark palette.
fn stage_color(stage: Stage) -> u32 {
    match stage {
        Stage::Idea => 0x7a_7a_85,
        Stage::Research => 0x6f_9e_d8,
        Stage::ResearchCondensed => 0x8f_8f_d8,
        Stage::DecisionPoint => 0xd9_a2_4a,
        Stage::Build => 0x9a_bf_5f,
        Stage::Done => 0x3f_bf_6f,
        Stage::Abandoned => 0xb0_5a_5a,
    }
}

/// Chip background: the stage color at a low constant alpha (0xRRGGBBAA).
fn chip_bg(stage: Stage) -> u32 {
    (stage_color(stage) << 8) | 0x2e
}

#[cfg(test)]
mod tests {
    use super::*;

    fn node(
        id: &str,
        name: &str,
        stage: Stage,
        status: &str,
        children: Vec<ProjectNode>,
    ) -> ProjectNode {
        ProjectNode {
            id: id.to_owned(),
            name: name.to_owned(),
            stage,
            status: status.to_owned(),
            children,
        }
    }

    #[test]
    fn tree_items_nest_children_and_collect_row_meta() {
        let forest = [node(
            "root",
            "Merida 0.1",
            Stage::Idea,
            "open",
            vec![
                node("c1", "Timeline modal", Stage::Done, "open", vec![]),
                node(
                    "c2",
                    "Docs pass",
                    Stage::Research,
                    "waiting on writer",
                    vec![node("c3", "tasklist", Stage::Idea, "open", vec![])],
                ),
            ],
        )];

        let mut rows = HashMap::new();
        let items: Vec<TreeItem> = forest
            .iter()
            .map(|n| tree_item(n, &mut rows, true))
            .collect();

        assert_eq!(items.len(), 1);
        assert_eq!(items[0].label, "Merida 0.1");
        assert!(items[0].is_expanded());
        assert_eq!(items[0].children.len(), 2);
        assert_eq!(items[0].children[1].label, "Docs pass");
        assert_eq!(items[0].children[1].children[0].label, "tasklist");
        assert!(!items[0].children[0].is_expanded(), "roots only expand");

        assert_eq!(rows.len(), 4);
        assert_eq!(rows["c1"].stage, Stage::Done);
        assert_eq!(rows["c2"].status, "waiting on writer");
        assert_eq!(rows["c3"].stage, Stage::Idea);
    }

    #[test]
    fn chip_colors_differ_across_stages() {
        let stages = [
            Stage::Idea,
            Stage::Research,
            Stage::ResearchCondensed,
            Stage::DecisionPoint,
            Stage::Build,
            Stage::Done,
            Stage::Abandoned,
        ];
        let mut colors: Vec<u32> = stages.iter().map(|s| stage_color(*s)).collect();
        colors.sort_unstable();
        colors.dedup();
        assert_eq!(colors.len(), stages.len(), "one color per stage");
    }
}
