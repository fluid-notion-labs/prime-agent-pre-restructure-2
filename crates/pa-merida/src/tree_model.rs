//! Renderer-neutral tree model for the 2D data surface (S0, text only).
//!
//! No gpui types. A [`DataProvider`] exposes any data as a tree with paged
//! children and optional links. [`TreeModel`] holds view state (expanded set,
//! selection) keyed by child-index paths, flattens the visible rows for a
//! range without materialising whole nodes, and handles key navigation and
//! link jumps. [`JsonProvider`] adapts `serde_json::Value`.

use std::collections::{BTreeMap, HashMap};
use std::ops::Range;
use std::sync::{Arc, Mutex};

use serde_json::Value;

/// Opaque node handle, valid for one provider.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct NodeId(pub u64);

/// What sort of value a node holds, so renderers can style by type.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum NodeKind {
    Object,
    Array,
    String,
    Number,
    Boolean,
    Null,
    /// A string value that points at another node (`"#/a/b"`).
    Link,
}

/// What a renderer needs to draw one node.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct NodeView {
    pub label: String,
    pub has_children: bool,
    pub kind: NodeKind,
}

/// A non-tree edge, shown as text and jumpable.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Link {
    pub from: NodeId,
    pub to: NodeId,
    pub label: String,
}

/// Pure data source. Reads must be cheap; `children` is paged.
pub trait DataProvider {
    fn root(&self) -> NodeId;
    fn child_count(&self, n: NodeId) -> usize;
    /// Children `range` of `n`, clamped to `child_count`.
    fn children(&self, n: NodeId, range: Range<usize>) -> Vec<NodeId>;
    fn node(&self, n: NodeId) -> NodeView;
    fn links(&self, n: NodeId) -> Vec<Link>;
    /// Child-index path from the root to `n`.
    fn locate(&self, n: NodeId) -> Option<Vec<usize>>;
    /// Stable human path of `n`, for references.
    fn path(&self, n: NodeId) -> String;
    /// Changes when the data changes (renderer redraws).
    fn version(&self) -> u64;
    /// Weight of a leaf, for area views. A node with children weighs the sum of
    /// its children (see [`subtree_weight`]); this is only asked for leaves.
    fn leaf_weight(&self, _n: NodeId) -> u64 {
        1
    }
}

/// Weight of `n`: its own `leaf_weight` when it has no children, else the sum of its children.
pub fn subtree_weight<P: DataProvider>(provider: &P, n: NodeId) -> u64 {
    let count = provider.child_count(n);
    if count == 0 {
        return provider.leaf_weight(n);
    }
    provider
        .children(n, 0..count)
        .into_iter()
        .fold(0u64, |sum, child| sum.saturating_add(subtree_weight(provider, child)))
}

/// Points at a node; handed to the composer on Enter.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Reference {
    pub id: NodeId,
    pub path: String,
}

/// One visible line.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Row {
    pub depth: usize,
    pub label: String,
    pub has_children: bool,
    /// Value kind, for styling.
    pub kind: NodeKind,
    /// Number of children (0 for leaves).
    pub count: usize,
    pub expanded: bool,
    pub id: NodeId,
    /// Child-index path from the root.
    pub index_path: Vec<usize>,
    /// Link lines, e.g. "-> /a/b".
    pub links: Vec<Link>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Key {
    Up,
    Down,
    Left,
    Right,
    Home,
    End,
    /// Follows the node's first link if it has one, else just references it.
    Enter,
}

#[derive(Default)]
struct Open {
    kids: BTreeMap<usize, Open>,
}

pub struct TreeModel<P: DataProvider> {
    provider: P,
    open_root: Option<Open>,
    selection: Vec<usize>,
}

impl<P: DataProvider> TreeModel<P> {
    pub fn new(provider: P) -> Self {
        Self { provider, open_root: None, selection: Vec::new() }
    }

    pub fn provider(&self) -> &P {
        &self.provider
    }

    /// Selected node as a child-index path (empty = root).
    pub fn selection(&self) -> &[usize] {
        &self.selection
    }

    pub fn reference(&self) -> Reference {
        let id = self.node_at(&self.selection).unwrap_or_else(|| self.provider.root());
        Reference { id, path: self.provider.path(id) }
    }

    fn node_at(&self, path: &[usize]) -> Option<NodeId> {
        let mut n = self.provider.root();
        for &i in path {
            n = *self.provider.children(n, i..i + 1).first()?;
        }
        Some(n)
    }

    fn open_at(&self, path: &[usize]) -> Option<&Open> {
        let mut o = self.open_root.as_ref()?;
        for i in path {
            o = o.kids.get(i)?;
        }
        Some(o)
    }

    pub fn is_expanded(&self, path: &[usize]) -> bool {
        self.open_at(path).is_some()
    }

    pub fn expand(&mut self, path: &[usize]) {
        let mut o = self.open_root.get_or_insert_with(Open::default);
        for i in path {
            o = o.kids.entry(*i).or_default();
        }
    }

    pub fn collapse(&mut self, path: &[usize]) {
        match path.split_last() {
            None => self.open_root = None,
            Some((last, parent)) => {
                let mut o = match self.open_root.as_mut() {
                    Some(o) => o,
                    None => return,
                };
                for i in parent {
                    o = match o.kids.get_mut(i) {
                        Some(k) => k,
                        None => return,
                    };
                }
                o.kids.remove(last);
            }
        }
    }

    fn visible_below(&self, o: &Open, n: NodeId) -> usize {
        let mut total = self.provider.child_count(n);
        for (&i, k) in &o.kids {
            if let Some(&c) = self.provider.children(n, i..i + 1).first() {
                total += self.visible_below(k, c);
            }
        }
        total
    }

    /// Row number of the node at `path` in the flattened view (it must be visible).
    pub fn row_index(&self, path: &[usize]) -> usize {
        let mut row = 0;
        let mut n = self.provider.root();
        let mut open = self.open_root.as_ref();
        for &i in path {
            row += 1 + i;
            if let Some(o) = open {
                for (&j, k) in o.kids.range(..i) {
                    if let Some(&c) = self.provider.children(n, j..j + 1).first() {
                        row += self.visible_below(k, c);
                    }
                }
            }
            let Some(&c) = self.provider.children(n, i..i + 1).first() else { break };
            n = c;
            open = open.and_then(|o| o.kids.get(&i));
        }
        row
    }

    /// Visible row count. Cost is the size of the expanded set, not the data.
    pub fn row_count(&self) -> usize {
        1 + self.open_root.as_ref().map_or(0, |o| self.visible_below(o, self.provider.root()))
    }

    /// Visible rows in `range` (clamped). Fetches only what the range needs.
    pub fn flatten(&self, range: Range<usize>) -> Vec<Row> {
        let mut skip = range.start;
        let mut left = range.end.saturating_sub(range.start);
        let mut out = Vec::new();
        let root = self.provider.root();
        self.walk(root, &mut Vec::new(), self.open_root.as_ref(), &mut skip, &mut left, &mut out);
        out
    }

    fn row(&self, id: NodeId, path: &[usize], open: bool) -> Row {
        let v = self.provider.node(id);
        Row {
            depth: path.len(),
            label: v.label,
            has_children: v.has_children,
            kind: v.kind,
            count: self.provider.child_count(id),
            expanded: open,
            id,
            index_path: path.to_vec(),
            links: self.provider.links(id),
        }
    }

    fn walk(
        &self,
        n: NodeId,
        path: &mut Vec<usize>,
        open: Option<&Open>,
        skip: &mut usize,
        left: &mut usize,
        out: &mut Vec<Row>,
    ) {
        if *left == 0 {
            return;
        }
        if *skip > 0 {
            *skip -= 1;
        } else {
            out.push(self.row(n, path, open.is_some()));
            *left -= 1;
        }
        let Some(open) = open else { return };
        let count = self.provider.child_count(n);
        let mut cursor = 0;
        let emit_plain = |this: &Self, from: usize, to: usize, path: &mut Vec<usize>, skip: &mut usize, left: &mut usize, out: &mut Vec<Row>| {
            let gap = to - from;
            let s = (*skip).min(gap);
            *skip -= s;
            let take = (gap - s).min(*left);
            if take > 0 {
                let a = from + s;
                for (k, c) in this.provider.children(n, a..a + take).into_iter().enumerate() {
                    path.push(a + k);
                    out.push(this.row(c, path, false));
                    path.pop();
                }
                *left -= take;
            }
        };
        for (&i, k) in &open.kids {
            if i >= count {
                break;
            }
            emit_plain(self, cursor, i, path, skip, left, out);
            if *left == 0 {
                return;
            }
            if let Some(&c) = self.provider.children(n, i..i + 1).first() {
                path.push(i);
                self.walk(c, path, Some(k), skip, left, out);
                path.pop();
            }
            if *left == 0 {
                return;
            }
            cursor = i + 1;
        }
        emit_plain(self, cursor, count, path, skip, left, out);
    }

    fn count_at(&self, path: &[usize]) -> usize {
        self.node_at(path).map_or(0, |n| self.provider.child_count(n))
    }

    fn last_visible(&self, mut path: Vec<usize>) -> Vec<usize> {
        while self.is_expanded(&path) {
            let c = self.count_at(&path);
            if c == 0 {
                break;
            }
            path.push(c - 1);
        }
        path
    }

    /// Apply a key; returns the reference of the selection afterwards.
    pub fn key(&mut self, key: Key) -> Reference {
        let sel = self.selection.clone();
        match key {
            Key::Home => self.selection = Vec::new(),
            Key::End => self.selection = self.last_visible(Vec::new()),
            Key::Down => {
                if self.is_expanded(&sel) && self.count_at(&sel) > 0 {
                    self.selection.push(0);
                } else {
                    let mut p = sel;
                    while let Some(i) = p.pop() {
                        if i + 1 < self.count_at(&p) {
                            p.push(i + 1);
                            self.selection = p;
                            break;
                        }
                    }
                }
            }
            Key::Up => {
                if let Some((&i, parent)) = sel.split_last() {
                    self.selection = if i == 0 {
                        parent.to_vec()
                    } else {
                        let mut p = parent.to_vec();
                        p.push(i - 1);
                        self.last_visible(p)
                    };
                }
            }
            Key::Right => {
                let has = self.node_at(&sel).is_some_and(|n| self.provider.node(n).has_children);
                if has {
                    if self.is_expanded(&sel) {
                        self.selection.push(0);
                    } else {
                        self.expand(&sel);
                    }
                }
            }
            Key::Left => {
                if self.is_expanded(&sel) {
                    self.collapse(&sel);
                } else {
                    self.selection.pop();
                }
            }
            Key::Enter => {
                if let Some(link) = self.node_at(&sel).and_then(|n| self.provider.links(n).into_iter().next()) {
                    self.jump(link.to);
                }
            }
        }
        self.reference()
    }

    /// Select `target`, expanding its ancestors. Returns false if unknown.
    pub fn jump(&mut self, target: NodeId) -> bool {
        let Some(path) = self.provider.locate(target) else { return false };
        for k in 0..path.len() {
            self.expand(&path[..k]);
        }
        self.selection = path;
        true
    }
}

struct Entry {
    index_path: Vec<usize>,
    pointer: String,
}

/// `serde_json::Value` as a tree. Node ids are interned lazily, so only
/// nodes that were asked for exist. A string value `"#/a/b"` is a link to
/// the node at JSON pointer `/a/b`.
pub struct JsonProvider {
    root: Arc<Value>,
    table: Mutex<(Vec<Entry>, HashMap<Vec<usize>, u64>)>,
    /// Non-negative numbers weigh their own value (sizes); everything else weighs 1.
    number_weights: bool,
}

impl JsonProvider {
    pub fn new(value: Value) -> Self {
        let p = Self {
            root: Arc::new(value),
            table: Mutex::new((Vec::new(), HashMap::new())),
            number_weights: false,
        };
        p.intern(Vec::new(), String::new());
        p
    }

    /// Like [`JsonProvider::new`], but a leaf number is its own weight (0 allowed).
    pub fn with_number_weights(value: Value) -> Self {
        Self { number_weights: true, ..Self::new(value) }
    }

    fn intern(&self, index_path: Vec<usize>, pointer: String) -> NodeId {
        let mut t = self.table.lock().unwrap();
        if let Some(&id) = t.1.get(&index_path) {
            return NodeId(id);
        }
        let id = t.0.len() as u64;
        t.1.insert(index_path.clone(), id);
        t.0.push(Entry { index_path, pointer });
        NodeId(id)
    }

    fn entry(&self, n: NodeId) -> (Vec<usize>, String) {
        let t = self.table.lock().unwrap();
        let e = &t.0[n.0 as usize];
        (e.index_path.clone(), e.pointer.clone())
    }

    fn value(&self, n: NodeId) -> &Value {
        let (path, _) = self.entry(n);
        let mut v: &Value = &self.root;
        for i in path {
            v = match v {
                Value::Array(a) => &a[i],
                Value::Object(m) => m.values().nth(i).expect("stale index"),
                _ => unreachable!("scalar has no children"),
            };
        }
        v
    }

    /// Interned node count (to assert laziness).
    pub fn interned(&self) -> usize {
        self.table.lock().unwrap().0.len()
    }

    fn resolve_pointer(&self, ptr: &str) -> Option<NodeId> {
        let mut v: &Value = &self.root;
        let mut path = Vec::new();
        let mut pointer = String::new();
        for seg in ptr.split('/').skip(1) {
            let (i, next) = match v {
                Value::Array(a) => {
                    let i: usize = seg.parse().ok()?;
                    (i, a.get(i)?)
                }
                Value::Object(m) => {
                    let i = m.keys().position(|k| k == seg)?;
                    (i, m.get(seg)?)
                }
                _ => return None,
            };
            path.push(i);
            pointer.push('/');
            pointer.push_str(seg);
            v = next;
        }
        Some(self.intern(path, pointer))
    }
}

fn scalar_text(v: &Value) -> String {
    match v {
        Value::String(s) => format!("{s:?}"),
        other => other.to_string(),
    }
}

impl DataProvider for JsonProvider {
    fn root(&self) -> NodeId {
        NodeId(0)
    }

    fn child_count(&self, n: NodeId) -> usize {
        match self.value(n) {
            Value::Array(a) => a.len(),
            Value::Object(m) => m.len(),
            _ => 0,
        }
    }

    fn children(&self, n: NodeId, range: Range<usize>) -> Vec<NodeId> {
        let count = self.child_count(n);
        let (path, pointer) = self.entry(n);
        let end = range.end.min(count);
        if range.start >= end {
            return Vec::new();
        }
        let v = self.value(n);
        (range.start..end)
            .map(|i| {
                let seg = match v {
                    Value::Object(m) => m.keys().nth(i).cloned().unwrap_or_default(),
                    _ => i.to_string(),
                };
                let mut p = path.clone();
                p.push(i);
                self.intern(p, format!("{pointer}/{seg}"))
            })
            .collect()
    }

    fn node(&self, n: NodeId) -> NodeView {
        let (path, pointer) = self.entry(n);
        let key = match (path.last(), pointer.rsplit('/').next()) {
            (Some(_), Some(k)) => k.to_string(),
            _ => "$".to_string(),
        };
        let v = self.value(n);
        // Containers show just their key (the view draws the child count);
        // scalars keep "key: value".
        let label = match v {
            Value::Object(_) | Value::Array(_) => key,
            s => format!("{key}: {}", scalar_text(s)),
        };
        let kind = match v {
            Value::Object(_) => NodeKind::Object,
            Value::Array(_) => NodeKind::Array,
            Value::String(s) if s.starts_with("#/") => NodeKind::Link,
            Value::String(_) => NodeKind::String,
            Value::Number(_) => NodeKind::Number,
            Value::Bool(_) => NodeKind::Boolean,
            Value::Null => NodeKind::Null,
        };
        NodeView { label, has_children: self.child_count(n) > 0, kind }
    }

    fn links(&self, n: NodeId) -> Vec<Link> {
        match self.value(n) {
            Value::String(s) if s.starts_with("#/") => self
                .resolve_pointer(&s[1..])
                .map(|to| vec![Link { from: n, to, label: format!("-> {}", &s[1..]) }])
                .unwrap_or_default(),
            _ => Vec::new(),
        }
    }

    fn locate(&self, n: NodeId) -> Option<Vec<usize>> {
        self.table.lock().unwrap().0.get(n.0 as usize).map(|e| e.index_path.clone())
    }

    fn path(&self, n: NodeId) -> String {
        let (_, p) = self.entry(n);
        if p.is_empty() { "/".into() } else { p }
    }

    fn version(&self) -> u64 {
        0
    }

    fn leaf_weight(&self, n: NodeId) -> u64 {
        match self.value(n) {
            Value::Number(num) if self.number_weights => {
                num.as_u64().unwrap_or_else(|| num.as_f64().map_or(0, |f| f.max(0.0) as u64))
            }
            _ => 1,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;
    use std::cell::Cell;
    use std::time::Instant;

    fn row(depth: usize, label: &str, has_children: bool, expanded: bool, path: &[usize]) -> (usize, String, bool, bool, Vec<usize>) {
        (depth, label.to_string(), has_children, expanded, path.to_vec())
    }

    fn shape(rows: &[Row]) -> Vec<(usize, String, bool, bool, Vec<usize>)> {
        rows.iter().map(|r| (r.depth, r.label.clone(), r.has_children, r.expanded, r.index_path.clone())).collect()
    }

    fn small() -> TreeModel<JsonProvider> {
        TreeModel::new(JsonProvider::new(json!({"a": {"b": 1, "c": [2, 3]}, "d": "x"})))
    }

    #[test]
    fn flatten_exact_rows() {
        let mut m = small();
        assert_eq!(shape(&m.flatten(0..99)), vec![row(0, "$", true, false, &[])]);
        m.expand(&[]);
        m.expand(&[0]);
        m.expand(&[0, 1]);
        assert_eq!(m.row_count(), 7);
        assert_eq!(
            shape(&m.flatten(0..99)),
            vec![
                row(0, "$", true, true, &[]),
                row(1, "a", true, true, &[0]),
                row(2, "b: 1", false, false, &[0, 0]),
                row(2, "c", true, true, &[0, 1]),
                row(3, "0: 2", false, false, &[0, 1, 0]),
                row(3, "1: 3", false, false, &[0, 1, 1]),
                row(1, "d: \"x\"", false, false, &[1]),
            ]
        );
        // A window in the middle equals the same slice of the full list.
        let all = m.flatten(0..99);
        assert_eq!(m.flatten(2..5), all[2..5].to_vec());
        m.collapse(&[0]);
        assert_eq!(m.row_count(), 3);
    }

    struct Huge {
        calls: Cell<usize>,
        fetched: Cell<usize>,
    }
    const N: usize = 1_000_000;
    impl DataProvider for Huge {
        fn root(&self) -> NodeId { NodeId(0) }
        fn child_count(&self, n: NodeId) -> usize { if n.0 == 0 { N } else { 0 } }
        fn children(&self, _n: NodeId, r: Range<usize>) -> Vec<NodeId> {
            self.calls.set(self.calls.get() + 1);
            let r = r.start..r.end.min(N);
            self.fetched.set(self.fetched.get() + r.len());
            r.map(|i| NodeId(i as u64 + 1)).collect()
        }
        fn node(&self, n: NodeId) -> NodeView {
            NodeView {
                label: format!("n{}", n.0),
                has_children: n.0 == 0,
                kind: if n.0 == 0 { NodeKind::Object } else { NodeKind::Number },
            }
        }
        fn links(&self, _: NodeId) -> Vec<Link> { Vec::new() }
        fn locate(&self, n: NodeId) -> Option<Vec<usize>> { Some(if n.0 == 0 { vec![] } else { vec![n.0 as usize - 1] }) }
        fn path(&self, n: NodeId) -> String { format!("/{}", n.0) }
        fn version(&self) -> u64 { 0 }
    }

    #[test]
    fn huge_children_stay_paged() {
        let mut m = TreeModel::new(Huge { calls: Cell::new(0), fetched: Cell::new(0) });
        m.expand(&[]);
        let t = Instant::now();
        assert_eq!(m.row_count(), N + 1);
        let rows = m.flatten(500_000..500_050);
        assert_eq!(rows.len(), 50);
        assert_eq!(rows[0].index_path, vec![499_999]);
        assert_eq!(m.provider().calls.get(), 1);
        assert_eq!(m.provider().fetched.get(), 50);
        // End and Up fetch single children only.
        m.key(Key::End);
        assert_eq!(m.selection(), &[N - 1]);
        assert!(m.provider().fetched.get() < 200);
        assert!(t.elapsed().as_millis() < 100);
    }

    #[test]
    fn huge_json_array_is_lazy() {
        let mut m = TreeModel::new(JsonProvider::new(Value::Array((0..N as u64).map(Value::from).collect())));
        m.expand(&[]);
        let t = Instant::now();
        let rows = m.flatten(999_990..1_000_001);
        assert_eq!(rows.len(), 11);
        assert_eq!(rows[10].label, "999999: 999999");
        assert!(m.provider().interned() < 30);
        assert!(t.elapsed().as_millis() < 100);
    }

    #[test]
    fn keys_move_selection_and_reference() {
        let mut m = small();
        assert_eq!(m.key(Key::Right).path, "/"); // expand root
        assert_eq!(m.key(Key::Down).path, "/a");
        assert_eq!(m.key(Key::Down).path, "/d"); // a collapsed
        assert_eq!(m.key(Key::Up).path, "/a");
        m.key(Key::Right); // expand a
        assert_eq!(m.key(Key::Right).path, "/a/b"); // into first child
        assert_eq!(m.key(Key::Down).path, "/a/c");
        m.key(Key::Right);
        assert_eq!(m.key(Key::End).path, "/d");
        assert_eq!(m.key(Key::Up).path, "/a/c/1"); // last visible of a
        assert_eq!(m.key(Key::Left).path, "/a/c"); // not open: to parent
        assert_eq!(m.key(Key::Left).path, "/a/c"); // open: collapse
        assert!(!m.is_expanded(&[0, 1]));
        assert_eq!(m.key(Key::Home).path, "/");
        assert_eq!(m.key(Key::Home).id, m.provider().root());
    }

    #[test]
    fn link_shows_as_text_and_jumps() {
        let mut m = TreeModel::new(JsonProvider::new(json!({"a": {"b": [10, 20]}, "ref": "#/a/b/1"})));
        m.expand(&[]);
        let rows = m.flatten(0..9);
        let r = rows.iter().find(|r| r.label.starts_with("ref")).unwrap();
        assert_eq!(r.links.len(), 1);
        assert_eq!(r.links[0].label, "-> /a/b/1");
        m.selection = vec![1];
        let rf = m.key(Key::Enter);
        assert_eq!(rf.path, "/a/b/1");
        assert_eq!(m.selection(), &[0, 0, 1]);
        assert!(m.is_expanded(&[0]) && m.is_expanded(&[0, 0]));
        let labels: Vec<_> = m.flatten(0..9).into_iter().map(|r| r.label).collect();
        assert!(labels.contains(&"1: 20".to_string()));
    }

    #[test]
    fn weights_sum_up_and_numbers_weigh_their_value_only_when_asked() {
        let value = serde_json::json!({"a": {"x": 5, "y": 0}, "b": 7, "c": "s"});
        let plain = JsonProvider::new(value.clone());
        assert_eq!(subtree_weight(&plain, plain.root()), 4);
        let sized = JsonProvider::with_number_weights(value);
        let root = sized.root();
        let kids = sized.children(root, 0..3);
        let weights: Vec<u64> = kids.iter().map(|&k| subtree_weight(&sized, k)).collect();
        assert_eq!(weights, vec![5, 7, 1]);
    }
}
