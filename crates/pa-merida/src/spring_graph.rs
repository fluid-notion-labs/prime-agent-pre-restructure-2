//! Renderer-neutral graph over the tree model: nodes plus edges, no gpui.
//!
//! Edges are parent-child edges and link edges (`"#/.."` refs). The graph is
//! built breadth first from the provider root, so it never walks a whole big
//! dataset: past `cap` nodes the rest collapses into one `+N` cluster node.

use std::collections::{BTreeSet, VecDeque};

use crate::tree_model::{DataProvider, NodeId};

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct GraphNode {
    pub label: String,
    /// Provider node; `None` for the `+N` cluster node.
    pub id: Option<NodeId>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum EdgeKind {
    Child,
    Link,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Edge {
    pub from: usize,
    pub to: usize,
    pub kind: EdgeKind,
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Graph {
    pub nodes: Vec<GraphNode>,
    pub edges: Vec<Edge>,
}

impl Graph {
    /// Breadth-first graph of at most `cap` nodes (`cap >= 2`). When nodes are
    /// left out, the last node is a cluster labelled `+N`, joined to every node
    /// that has left-out children. `N` counts the children of the shown nodes
    /// that are not shown, so it is a lower bound of the hidden descendants.
    pub fn from_provider<P: DataProvider>(provider: &P, cap: usize) -> Self {
        let cap = cap.max(2);
        let root = provider.root();
        let mut graph = Graph {
            nodes: vec![GraphNode { label: provider.node(root).label, id: Some(root) }],
            edges: Vec::new(),
        };
        let mut queue = VecDeque::from([(root, 0usize)]);
        let mut hidden = 0usize;
        let mut hidden_parents = BTreeSet::new();
        while let Some((id, index)) = queue.pop_front() {
            let count = provider.child_count(id);
            let take = count.min(cap - graph.nodes.len());
            for child in provider.children(id, 0..take) {
                let child_index = graph.nodes.len();
                graph.nodes.push(GraphNode { label: provider.node(child).label, id: Some(child) });
                graph.edges.push(Edge { from: index, to: child_index, kind: EdgeKind::Child });
                queue.push_back((child, child_index));
            }
            if take < count {
                hidden += count - take;
                hidden_parents.insert(index);
            }
        }
        if hidden > 0 {
            // Make room for the cluster node: the last node is a leaf in BFS order.
            let last = graph.nodes.len() - 1;
            graph.nodes.pop();
            hidden += 1;
            hidden_parents.remove(&last);
            graph.edges.retain(|edge| {
                if edge.to == last {
                    hidden_parents.insert(edge.from);
                }
                edge.to != last
            });
            let cluster = graph.nodes.len();
            graph.nodes.push(GraphNode { label: format!("+{hidden}"), id: None });
            for parent in hidden_parents {
                graph.edges.push(Edge { from: parent, to: cluster, kind: EdgeKind::Child });
            }
        }
        for index in 0..graph.nodes.len() {
            let Some(id) = graph.nodes[index].id else { continue };
            for link in provider.links(id) {
                let target = graph.index_of(link.to);
                if let Some(to) = target.filter(|&to| to != index) {
                    graph.edges.push(Edge { from: index, to, kind: EdgeKind::Link });
                }
            }
        }
        graph
    }

    pub fn index_of(&self, id: NodeId) -> Option<usize> {
        self.nodes.iter().position(|node| node.id == Some(id))
    }

    pub fn cluster(&self) -> Option<usize> {
        self.nodes.iter().position(|node| node.id.is_none())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::tree_model::JsonProvider;
    use serde_json::json;

    #[test]
    fn small_tree_has_child_and_link_edges() {
        let provider = JsonProvider::new(json!({"a": {"b": 1}, "l": "#/a/b"}));
        let graph = Graph::from_provider(&provider, 300);
        let labels: Vec<&str> = graph.nodes.iter().map(|n| n.label.as_str()).collect();
        assert_eq!(labels, ["$: {2}", "a: {1}", "l: \"#/a/b\"", "b: 1"]);
        let edges: Vec<(usize, usize, EdgeKind)> = graph.edges.iter().map(|e| (e.from, e.to, e.kind)).collect();
        assert_eq!(
            edges,
            [(0, 1, EdgeKind::Child), (0, 2, EdgeKind::Child), (1, 3, EdgeKind::Child), (2, 3, EdgeKind::Link)]
        );
    }

    #[test]
    fn over_the_cap_the_rest_collapses_into_one_cluster() {
        let provider = JsonProvider::new(json!({"big": (0..1000).collect::<Vec<u32>>()}));
        let graph = Graph::from_provider(&provider, 300);
        assert_eq!(graph.nodes.len(), 300);
        assert_eq!(graph.nodes[299], GraphNode { label: "+703".into(), id: None });
        assert_eq!(graph.edges.len(), 299);
        assert_eq!(graph.edges.last(), Some(&Edge { from: 1, to: 299, kind: EdgeKind::Child }));
    }

    #[test]
    fn exactly_cap_nodes_have_no_cluster() {
        let provider = JsonProvider::new(json!([1, 2, 3]));
        let graph = Graph::from_provider(&provider, 4);
        assert_eq!((graph.nodes.len(), graph.cluster()), (4, None));
    }
}
