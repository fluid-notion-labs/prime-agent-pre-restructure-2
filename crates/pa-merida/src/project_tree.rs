//! Sidebar project data, backed by the author's chronicle-tree crate.
//!
//! The sidebar needs a forest of named nodes with a stage and a status per
//! row. chronicle-tree owns exactly that model in an append-only SQLite
//! event log; this module is the thin adapter between the store and the
//! window layer:
//!
//! - [`ProjectNode`] is the window-friendly row tree (children nested, no
//!   chronicle types beyond [`Stage`], which chip rendering wants).
//! - [`ProjectSource`] is the seam the sidebar reads through, so the data
//!   source can later swap (a remote session tree, a second store) without
//!   the view changing.
//! - [`LocalChronicle`] is today's [`ProjectSource`]: a file-backed
//!   [`Chronicle`] the app owns, seeded once with a demo project.

use std::path::{Path, PathBuf};

use anyhow::{Context, Result};
use chronicle_tree::{Chronicle, NodeId, NodeType, Stage, State};
use serde_json::json;

/// One sidebar row: a named project node at a stage, children nested.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ProjectNode {
    /// Stable chronicle node id (uuid string); doubles as the tree row id.
    pub id: String,
    /// Display name of the node.
    pub name: String,
    /// Pipeline position; drives the chip color.
    pub stage: Stage,
    /// Free-form status text; shown in the chip alongside the stage.
    pub status: String,
    /// Children in sibling order.
    pub children: Vec<ProjectNode>,
}

/// Where the sidebar's project forest comes from.
pub trait ProjectSource {
    /// The project forest: roots in sibling order, children nested.
    ///
    /// # Errors
    /// Returns an error when the source cannot produce its forest.
    fn forest(&self) -> Result<Vec<ProjectNode>>;
}

/// File-backed chronicle store owned by the app; the seeded demo project is
/// the sidebar's initial data.
pub struct LocalChronicle {
    chronicle: Chronicle,
    db_path: PathBuf,
}

impl LocalChronicle {
    /// Open (creating parent directories as needed) the sidebar's database
    /// and seed the demo project when the event log is empty.
    ///
    /// # Errors
    /// Returns an error when the database cannot be opened, or when a
    /// seeding op fails validation.
    pub fn open_or_seed(db_path: &Path) -> Result<Self> {
        if let Some(parent) = db_path.parent() {
            std::fs::create_dir_all(parent)
                .with_context(|| format!("creating sidebar db directory {}", parent.display()))?;
        }
        let mut chronicle = Chronicle::open(db_path)
            .with_context(|| format!("opening sidebar db {}", db_path.display()))?;
        if chronicle.max_seq()? == 0 {
            seed_demo_project(&mut chronicle)?;
        }
        Ok(Self {
            chronicle,
            db_path: db_path.to_owned(),
        })
    }

    /// Path of the SQLite database this store owns.
    #[must_use]
    pub fn db_path(&self) -> &Path {
        &self.db_path
    }

    /// Current head state of the event log.
    ///
    /// # Errors
    /// Returns an error when the head cannot be read from the database.
    pub fn head(&self) -> Result<State> {
        self.chronicle.head().context("reading chronicle head")
    }

    /// Apply one op through the chronicle Op builder, so every mutation
    /// stays an append-only, note-carrying op.
    ///
    /// # Errors
    /// Returns an error when the op fails validation (gates, cas guards).
    pub fn apply<F>(&mut self, actor: &str, note: &str, build: F) -> Result<()>
    where
        F: FnOnce(&mut chronicle_tree::Op<'_>) -> Result<()>,
    {
        let mut op = self.chronicle.op(actor, note);
        build(&mut op)?;
        op.commit()?;
        Ok(())
    }
}

impl ProjectSource for LocalChronicle {
    fn forest(&self) -> Result<Vec<ProjectNode>> {
        let state = self.chronicle.head().context("reading chronicle head")?;
        Ok(forest_from_state(&state))
    }
}

/// Convert a folded chronicle state into the sidebar's row tree: parentless
/// nodes become roots, children nest in sibling order.
fn forest_from_state(state: &State) -> Vec<ProjectNode> {
    state
        .nodes
        .values()
        .filter(|node| node.parent.is_none())
        .map(|node| node_from_state(state, node.id))
        .collect()
}

/// One node (by id) plus its nested children; a node missing from the state
/// folds to an empty row rather than panicking.
fn node_from_state(state: &State, id: NodeId) -> ProjectNode {
    let Some(node) = state.node(id) else {
        return ProjectNode {
            id: id.to_string(),
            name: String::new(),
            stage: Stage::Idea,
            status: String::new(),
            children: Vec::new(),
        };
    };
    ProjectNode {
        id: node.id.to_string(),
        name: node.name().to_owned(),
        stage: node.stage,
        status: node.status.clone(),
        children: state
            .children(id)
            .into_iter()
            .map(|child| node_from_state(state, child))
            .collect(),
    }
}

/// Seed the demo project: one root with three driven children, one of them
/// routed to the `code` shape with its tasklist scaffold.
///
/// # Errors
/// Returns an error when any op in the seed fails validation.
fn seed_demo_project(chronicle: &mut Chronicle) -> Result<()> {
    let mut op = chronicle.op("merida", "seed demo project");
    let root = op.create(NodeType::Task, "Merida 0.1")?;
    let timeline = op.create_under(root, NodeType::Task, "Timeline modal")?;
    let sidebar = op.create_under(root, NodeType::Task, "Sidebar polish")?;
    let docs = op.create_under(root, NodeType::Doc, "Docs pass")?;

    // Timeline modal drives the full pipeline, so the forest shows a routed
    // tasklist and a done node.
    op.stage(timeline, Stage::Idea, Stage::Research)?;
    op.patch(
        timeline,
        json!({ "findings": "Event log maps cleanly onto a scrobble-style timeline." }),
    )?;
    op.stage(timeline, Stage::Research, Stage::ResearchCondensed)?;
    op.stage(timeline, Stage::ResearchCondensed, Stage::DecisionPoint)?;
    op.route(timeline, "code")?;
    op.patch(
        timeline,
        json!({ "decision": "Ship the log-driven timeline behind the composer.",
                "build_verified": "chronicle golden tests stay green" }),
    )?;
    op.stage(timeline, Stage::DecisionPoint, Stage::Build)?;
    op.stage(timeline, Stage::Build, Stage::Done)?;

    // The other two children sit at earlier stages so the chips vary.
    op.stage(sidebar, Stage::Idea, Stage::Research)?;
    op.status(sidebar, "open", "in research")?;
    op.stage(docs, Stage::Idea, Stage::Research)?;
    op.status(docs, "open", "waiting on writer")?;

    op.commit()?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A unique db under the crate-local `tmp/` directory, removed on drop;
    /// never `/tmp` (house rule: scratch stays in-crate).
    struct TmpDb(PathBuf);

    impl TmpDb {
        fn new(label: &str) -> Self {
            Self(Path::new("tmp").join(format!(
                "merida-sidebar-{label}-{}.db",
                uuid::Uuid::new_v4()
            )))
        }

        fn path(&self) -> &Path {
            &self.0
        }
    }

    impl Drop for TmpDb {
        fn drop(&mut self) {
            let _ = std::fs::remove_file(&self.0);
        }
    }

    fn root_names(forest: &[ProjectNode]) -> Vec<String> {
        forest.iter().map(|n| n.name.clone()).collect()
    }

    fn child_names(node: &ProjectNode) -> Vec<String> {
        node.children.iter().map(|c| c.name.clone()).collect()
    }

    #[test]
    fn seed_builds_the_demo_forest() {
        let db = TmpDb::new("forest");
        let source = LocalChronicle::open_or_seed(db.path()).expect("seed succeeds");
        let forest = source.forest().expect("forest reads back");
        assert_eq!(root_names(&forest), ["Merida 0.1"]);

        let root = &forest[0];
        assert_eq!(
            child_names(root),
            ["Timeline modal", "Sidebar polish", "Docs pass"]
        );

        let timeline = &root.children[0];
        assert_eq!(timeline.stage, Stage::Done);
        // Scaffold siblings share created_seq, so their order falls back to
        // uuid order (chronicle behavior); compare as a set.
        let mut scaffold = child_names(timeline);
        scaffold.sort();
        assert_eq!(
            scaffold,
            ["acceptance_criteria", "tasklist", "test_scenarios"]
        );

        let sidebar = &root.children[1];
        assert_eq!(sidebar.stage, Stage::Research);
        assert_eq!(sidebar.status, "in research");

        let docs = &root.children[2];
        assert_eq!(docs.stage, Stage::Research);
        assert_eq!(docs.status, "waiting on writer");
    }

    #[test]
    fn reopening_an_existing_db_does_not_reseed() {
        let db = TmpDb::new("reopen");
        {
            let source = LocalChronicle::open_or_seed(db.path()).expect("first open seeds");
            assert_eq!(source.forest().expect("forest").len(), 1);
        }
        let source = LocalChronicle::open_or_seed(db.path()).expect("second open reuses");
        let forest = source.forest().expect("forest");
        assert_eq!(root_names(&forest), ["Merida 0.1"], "exactly one root");
    }

    #[test]
    fn forest_reflects_later_ops() {
        let db = TmpDb::new("mutate");
        let mut source = LocalChronicle::open_or_seed(db.path()).expect("seed succeeds");
        let id = {
            let head = source.head().expect("head reads");
            head.nodes
                .values()
                .find(|n| n.name() == "Sidebar polish")
                .expect("seeded node exists")
                .id
        };
        source
            .apply("merida", "rename sidebar polish", |op| {
                op.rename(id, "Sidebar theme sync")?;
                Ok(())
            })
            .expect("rename op applies");
        let forest = source.forest().expect("forest");
        assert!(child_names(&forest[0]).contains(&"Sidebar theme sync".to_owned()));
    }

    #[test]
    fn db_path_is_the_one_we_opened() {
        let db = TmpDb::new("path");
        let source = LocalChronicle::open_or_seed(db.path()).expect("open succeeds");
        assert_eq!(source.db_path(), db.path());
    }
}
