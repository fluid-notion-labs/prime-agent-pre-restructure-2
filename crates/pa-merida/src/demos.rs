//! The one registry of demos. The demo bar lists these, the demo screen builds them.
//! To add a demo: add a `DemoId`, a `DEMOS` row and a `build_*` fn; nothing else changes.

use gpui::{App, AppContext, Entity};
use serde_json::{json, Value};

use crate::spring_view::SpringView;
use crate::tree_view::TreeView;
use crate::treemap_view::{demo_dir_sizes, TreemapView};

/// A JSON value from `--tree <file>` (title, value), shown in place of the sample data.
pub type TreeFile = Option<(String, Value)>;

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum DemoId {
    Text,
    Tree,
    Spring,
    Treemap,
    Others,
}

/// Which bar button a demo lives under. `3D` has no demos yet; the bar shows it disabled.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Kind {
    Text,
    TwoD,
    ThreeD,
}

pub struct DemoDef {
    pub id: DemoId,
    pub label: &'static str,
    pub kind: Kind,
    build: fn(&TreeFile, &mut App) -> DemoView,
}

pub const DEMOS: &[DemoDef] = &[
    DemoDef { id: DemoId::Text, label: "Text", kind: Kind::Text, build: build_text },
    DemoDef { id: DemoId::Tree, label: "tree", kind: Kind::TwoD, build: build_tree },
    DemoDef { id: DemoId::Spring, label: "spring graph", kind: Kind::TwoD, build: build_spring },
    DemoDef { id: DemoId::Treemap, label: "treemap", kind: Kind::TwoD, build: build_treemap },
    DemoDef { id: DemoId::Others, label: "others", kind: Kind::TwoD, build: build_others },
];

impl DemoId {
    pub fn def(self) -> &'static DemoDef {
        DEMOS.iter().find(|d| d.id == self).expect("every DemoId is in DEMOS")
    }

    pub fn build(self, file: &TreeFile, cx: &mut App) -> DemoView {
        (self.def().build)(file, cx)
    }
}

/// The 2D demos, in bar order.
pub fn two_d() -> impl Iterator<Item = &'static DemoDef> {
    DEMOS.iter().filter(|d| d.kind == Kind::TwoD)
}

/// A built demo. Every demo has a text tree, the keyboard surface.
#[derive(Clone)]
pub enum DemoView {
    Tree(Entity<TreeView>),
    /// A drawn graph wrapping its text tree.
    Spring(Entity<SpringView>),
    /// A drawn treemap wrapping its text tree.
    Treemap(Entity<TreemapView>),
}

impl DemoView {
    pub fn tree(&self, cx: &App) -> Entity<TreeView> {
        match self {
            Self::Tree(tree) => tree.clone(),
            Self::Spring(spring) => spring.read(cx).tree().clone(),
            Self::Treemap(treemap) => treemap.read(cx).tree().clone(),
        }
    }
}

fn file_or(file: &TreeFile, title: &str, sample: fn() -> Value) -> (String, Value) {
    file.clone().unwrap_or_else(|| (title.to_owned(), sample()))
}

fn build_text(file: &TreeFile, cx: &mut App) -> DemoView {
    let (title, value) = file_or(file, "Text", demo_2d);
    DemoView::Tree(cx.new(|cx| TreeView::new(&title, value, cx)))
}

fn build_tree(file: &TreeFile, cx: &mut App) -> DemoView {
    let (title, value) = file_or(file, "tree", demo_2d);
    DemoView::Tree(cx.new(|cx| TreeView::new(&title, value, cx)))
}

fn build_spring(file: &TreeFile, cx: &mut App) -> DemoView {
    let (_, value) = file_or(file, "spring graph", demo_sample);
    DemoView::Spring(cx.new(|cx| SpringView::new("spring graph", value, cx)))
}

fn build_treemap(_file: &TreeFile, cx: &mut App) -> DemoView {
    DemoView::Treemap(cx.new(|cx| TreemapView::new("treemap: working dir sizes", demo_dir_sizes(), cx)))
}

fn build_others(_file: &TreeFile, cx: &mut App) -> DemoView {
    DemoView::Tree(cx.new(|cx| TreeView::new("others", demo_others(), cx)))
}

/// Text and tree demos: the sample document at the root, plus the big array as
/// one more child. The sample's links are pointers from the sample's own root,
/// so the sample must sit at the tree root for them to resolve.
pub fn demo_2d() -> Value {
    let mut root = demo_sample();
    if let Value::Object(m) = &mut root {
        m.insert("big-array".into(), demo_big_array());
    }
    root
}

/// Others demo: further demos (git branches/worktrees, if in a repo).
pub fn demo_others() -> Value {
    let mut root = serde_json::Map::new();
    match demo_git() {
        Some(git) => root.insert("git".into(), git),
        None => root.insert("git".into(), json!("not in a git repo")),
    };
    Value::Object(root)
}
pub fn demo_sample() -> Value {
    serde_json::from_str(include_str!("../fixtures/tree/sample.json")).unwrap_or(Value::Null)
}

fn demo_big_array() -> Value {
    json!({
        "10k": (0..10_000).collect::<Vec<u32>>(),
        "1M": (0..1_000_000).collect::<Vec<u32>>(),
    })
}

fn git_lines(args: &[&str]) -> Option<Vec<String>> {
    let out = std::process::Command::new("git").args(args).output().ok()?;
    out.status.success().then(|| {
        String::from_utf8_lossy(&out.stdout).lines().map(str::to_owned).collect()
    })
}

fn demo_git() -> Option<Value> {
    let branches = git_lines(&["branch", "--format=%(refname:short)"])?;
    let worktrees: Vec<String> = git_lines(&["worktree", "list"])?;
    Some(json!({ "branches": branches, "worktrees": worktrees }))
}
