//! Facet-neutral 2D diagram view: graph model, layered layout, bitmap
//! renderer, pan/zoom and click-to-reference.
//!
//! No dependency on UI types: a facet registry adopts [`DiagramView`] as is.
//! Parsing and layout are pure and cheap and run when the row is built, never
//! in paint. Rasterizing runs on the [`ViewSurface`] worker, so a slow or
//! hanging renderer never delays paint. Parse errors show in place as
//! `Slot::Failed`. The bitmap has boxes and edges only; labels are drawn by
//! the window layer from [`Layout::nodes`].

use std::collections::HashMap;
use std::sync::Arc;

use serde::Deserialize;

use crate::view_surface::{
    hit_test, Bitmap, HitTarget, Renderer, Slot, ViewKey, ViewSurface, Viewport,
};

const NODE_W: f32 = 120.0;
const NODE_H: f32 = 40.0;
const GAP_X: f32 = 40.0;
const GAP_Y: f32 = 60.0;
const CACHE_BUDGET_BYTES: usize = 64 * 1024 * 1024;
const MAX_SIDE: u32 = 8192;

#[derive(Debug, Clone, PartialEq, Deserialize)]
pub(crate) struct GraphNode {
    pub(crate) id: String,
    #[serde(default)]
    pub(crate) label: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Deserialize)]
pub(crate) struct GraphEdge {
    pub(crate) from: String,
    pub(crate) to: String,
}

/// The `{nodes, edges}` JSON an agent writes in a fenced `diagram` block.
#[derive(Debug, Clone, PartialEq, Deserialize)]
pub(crate) struct Graph {
    pub(crate) nodes: Vec<GraphNode>,
    #[serde(default)]
    pub(crate) edges: Vec<GraphEdge>,
}

/// What a click on a node sends to the composer.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct Reference {
    pub(crate) kind: &'static str,
    pub(crate) id: String,
}

#[derive(Debug, Clone, PartialEq)]
pub(crate) struct PlacedNode {
    pub(crate) id: String,
    pub(crate) label: String,
    pub(crate) rank: usize,
    pub(crate) x: f32,
    pub(crate) y: f32,
}

#[derive(Debug, Clone, PartialEq)]
pub(crate) struct Layout {
    pub(crate) nodes: Vec<PlacedNode>,
    /// Index pairs into `nodes`.
    pub(crate) edges: Vec<(usize, usize)>,
    pub(crate) width: f32,
    pub(crate) height: f32,
}

/// Text of the first fenced ```diagram block, if any.
pub(crate) fn extract_diagram_block(text: &str) -> Option<&str> {
    let start = text.find("```diagram")?;
    let body = &text[start + "```diagram".len()..];
    let body = body.strip_prefix('\n').unwrap_or(body);
    let end = body.find("```")?;
    Some(body[..end].trim())
}

/// Layered layout: rank = longest path from a source (edges that would close
/// a cycle are ignored), order inside a rank by mean predecessor position.
pub(crate) fn layout(graph: &Graph) -> Result<Layout, String> {
    let index: HashMap<&str, usize> = graph
        .nodes
        .iter()
        .enumerate()
        .map(|(i, n)| (n.id.as_str(), i))
        .collect();
    if index.len() != graph.nodes.len() {
        return Err("diagram has duplicate node ids".to_string());
    }
    let mut edges = Vec::new();
    for e in &graph.edges {
        match (index.get(e.from.as_str()), index.get(e.to.as_str())) {
            (Some(&a), Some(&b)) => edges.push((a, b)),
            _ => return Err(format!("edge {} -> {} names an unknown node", e.from, e.to)),
        }
    }
    let n = graph.nodes.len();
    let mut rank = vec![0usize; n];
    for _ in 0..n {
        let mut changed = false;
        for &(a, b) in &edges {
            if a != b && rank[b] < rank[a] + 1 && rank[a] + 1 < n {
                rank[b] = rank[a] + 1;
                changed = true;
            }
        }
        if !changed {
            break;
        }
    }
    let max_rank = rank.iter().copied().max().unwrap_or(0);
    let mut position = vec![0usize; n];
    let mut rows: Vec<Vec<usize>> = vec![Vec::new(); max_rank + 1];
    for r in 0..=max_rank {
        let mut members: Vec<usize> = (0..n).filter(|&i| rank[i] == r).collect();
        let mean = |i: usize| -> f32 {
            let preds: Vec<f32> = edges
                .iter()
                .filter(|&&(a, b)| b == i && rank[a] < r)
                .map(|&(a, _)| position[a] as f32)
                .collect();
            if preds.is_empty() {
                i as f32 * 1e-3
            } else {
                preds.iter().sum::<f32>() / preds.len() as f32
            }
        };
        members.sort_by(|&a, &b| mean(a).total_cmp(&mean(b)));
        for (slot, &i) in members.iter().enumerate() {
            position[i] = slot;
        }
        rows[r] = members;
    }
    let widest = rows.iter().map(Vec::len).max().unwrap_or(0);
    let nodes = graph
        .nodes
        .iter()
        .enumerate()
        .map(|(i, node)| PlacedNode {
            id: node.id.clone(),
            label: node.label.clone().unwrap_or_else(|| node.id.clone()),
            rank: rank[i],
            x: position[i] as f32 * (NODE_W + GAP_X),
            y: rank[i] as f32 * (NODE_H + GAP_Y),
        })
        .collect();
    let width = widest as f32 * (NODE_W + GAP_X) - if widest > 0 { GAP_X } else { 0.0 };
    let height = (max_rank + 1) as f32 * (NODE_H + GAP_Y) - GAP_Y;
    Ok(Layout { nodes, edges, width: width.max(0.0), height: height.max(0.0) })
}

fn content_hash(source: &str) -> u64 {
    source.bytes().fold(0xcbf29ce484222325, |h, b| (h ^ u64::from(b)).wrapping_mul(0x100000001b3))
}

/// Draws boxes and edges into an RGBA bitmap of the key's pixel size.
struct DiagramRenderer {
    layout: Layout,
}

impl Renderer for DiagramRenderer {
    fn render(&self, key: ViewKey) -> Result<Bitmap, String> {
        if key.width == 0 || key.height == 0 || key.width > MAX_SIDE || key.height > MAX_SIDE {
            return Err("diagram size out of range".to_string());
        }
        let scale = key.width as f32 / self.layout.width.max(1.0);
        let (w, h) = (key.width as i64, key.height as i64);
        let mut pixels = vec![0u8; (w * h * 4) as usize];
        let mut put = |x: i64, y: i64| {
            if (0..w).contains(&x) && (0..h).contains(&y) {
                let at = ((y * w + x) * 4) as usize;
                pixels[at..at + 4].copy_from_slice(&[255, 255, 255, 255]);
            }
        };
        for &(a, b) in &self.layout.edges {
            let (from, to) = (&self.layout.nodes[a], &self.layout.nodes[b]);
            let (x0, y0) = ((from.x + NODE_W / 2.0) * scale, (from.y + NODE_H) * scale);
            let (x1, y1) = ((to.x + NODE_W / 2.0) * scale, to.y * scale);
            let steps = (x1 - x0).abs().max((y1 - y0).abs()).ceil().max(1.0) as i64;
            for s in 0..=steps {
                let t = s as f32 / steps as f32;
                put((x0 + (x1 - x0) * t) as i64, (y0 + (y1 - y0) * t) as i64);
            }
        }
        for node in &self.layout.nodes {
            let (x0, y0) = ((node.x * scale) as i64, (node.y * scale) as i64);
            let (x1, y1) = (((node.x + NODE_W) * scale) as i64, ((node.y + NODE_H) * scale) as i64);
            for x in x0..=x1 {
                put(x, y0);
                put(x, y1);
            }
            for y in y0..=y1 {
                put(x0, y);
                put(x1, y);
            }
        }
        Ok(Bitmap { width: key.width, height: key.height, pixels: pixels.into() })
    }
}

/// One diagram on the shared view surface.
pub(crate) struct DiagramView {
    outcome: Result<Loaded, String>,
    viewport: Viewport,
}

struct Loaded {
    layout: Layout,
    targets: Vec<HitTarget>,
    hash: u64,
    surface: ViewSurface,
}

impl DiagramView {
    /// Parse and lay out `source` (the JSON of a `diagram` block). A bad
    /// source is kept and reported by [`DiagramView::slot`].
    pub(crate) fn new(source: &str, on_ready: Arc<dyn Fn() + Send + Sync>) -> Self {
        let outcome = serde_json::from_str::<Graph>(source)
            .map_err(|e| format!("invalid diagram: {e}"))
            .and_then(|graph| layout(&graph))
            .map(|layout| {
                let targets = layout
                    .nodes
                    .iter()
                    .map(|n| HitTarget { id: n.id.clone(), x: n.x, y: n.y, w: NODE_W, h: NODE_H })
                    .collect();
                let surface = ViewSurface::new(
                    Arc::new(DiagramRenderer { layout: layout.clone() }),
                    CACHE_BUDGET_BYTES,
                    on_ready,
                );
                Loaded { layout, targets, hash: content_hash(source), surface }
            });
        Self { outcome, viewport: Viewport::identity() }
    }

    pub(crate) fn layout(&self) -> Option<&Layout> {
        self.outcome.as_ref().ok().map(|l| &l.layout)
    }

    /// Non-blocking state for paint. Pixel size is the layout size.
    pub(crate) fn slot(&mut self) -> Slot {
        match &mut self.outcome {
            Err(message) => Slot::Failed(message.clone()),
            Ok(loaded) => {
                let key = ViewKey {
                    content_hash: loaded.hash,
                    width: loaded.layout.width.ceil().max(1.0) as u32,
                    height: loaded.layout.height.ceil().max(1.0) as u32,
                    dpi_milli: 1000,
                };
                loaded.surface.slot(key)
            }
        }
    }

    /// True when a finished render needs one redraw.
    pub(crate) fn poll(&mut self) -> bool {
        self.outcome.as_mut().map(|l| l.surface.poll()).unwrap_or(false)
    }

    pub(crate) fn viewport(&self) -> Viewport {
        self.viewport
    }

    pub(crate) fn pan_by(&mut self, dx: f32, dy: f32) {
        self.viewport.pan_x += dx;
        self.viewport.pan_y += dy;
    }

    pub(crate) fn zoom_at(&mut self, x: f32, y: f32, factor: f32) {
        self.viewport = self.viewport.zoom_at(x, y, factor);
    }

    /// Click at a screen point: the node under it as a reference.
    pub(crate) fn click(&self, x: f32, y: f32) -> Option<Reference> {
        let loaded = self.outcome.as_ref().ok()?;
        hit_test(self.viewport, &loaded.targets, x, y)
            .map(|id| Reference { kind: "node", id: id.to_string() })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::time::{Duration, Instant};

    const THREE: &str = r#"{"nodes":[{"id":"a"},{"id":"b","label":"Bee"},{"id":"c"}],
        "edges":[{"from":"a","to":"b"},{"from":"a","to":"c"}]}"#;

    fn placed(id: &str, label: &str, rank: usize, x: f32, y: f32) -> PlacedNode {
        PlacedNode { id: id.into(), label: label.into(), rank, x, y }
    }

    #[test]
    fn a_three_node_dag_gets_fixed_ranks_and_positions() {
        let graph: Graph = serde_json::from_str(THREE).unwrap();
        assert_eq!(
            layout(&graph),
            Ok(Layout {
                nodes: vec![
                    placed("a", "a", 0, 0.0, 0.0),
                    placed("b", "Bee", 1, 0.0, 100.0),
                    placed("c", "c", 1, 160.0, 100.0),
                ],
                edges: vec![(0, 1), (0, 2)],
                width: 280.0,
                height: 140.0,
            })
        );
    }

    #[test]
    fn a_fenced_block_is_extracted_and_a_click_yields_one_reference() {
        let text = format!("here\n```diagram\n{THREE}\n```\nbye");
        let mut view = DiagramView::new(extract_diagram_block(&text).unwrap(), Arc::new(|| {}));
        view.zoom_at(0.0, 0.0, 2.0);
        view.pan_by(10.0, 0.0);
        let hit = view.click(10.0 + 2.0 * 180.0, 2.0 * 110.0);
        let miss = view.click(500.0, 500.0);
        assert_eq!((hit, miss), (Some(Reference { kind: "node", id: "c".into() }), None));
    }

    #[test]
    fn a_bad_source_shows_its_error_in_place() {
        let mut view = DiagramView::new("{nodes", Arc::new(|| {}));
        let edge = r#"{"nodes":[{"id":"a"}],"edges":[{"from":"a","to":"z"}]}"#;
        let mut dangling = DiagramView::new(edge, Arc::new(|| {}));
        assert_eq!(
            (view.slot(), dangling.slot()),
            (
                Slot::Failed("invalid diagram: key must be a string at line 1 column 2".into()),
                Slot::Failed("edge a -> z names an unknown node".into())
            )
        );
    }

    #[test]
    fn a_diagram_renders_off_paint_and_then_is_ready() {
        let mut view = DiagramView::new(THREE, Arc::new(|| {}));
        let first = view.slot();
        let deadline = Instant::now() + Duration::from_secs(5);
        while !view.poll() {
            assert!(Instant::now() < deadline, "render never finished");
            std::thread::yield_now();
        }
        let Slot::Ready(bitmap) = view.slot() else { panic!("not ready") };
        assert_eq!((first, bitmap.width, bitmap.height), (Slot::Loading, 280, 140));
        assert!(bitmap.pixels.iter().any(|&p| p != 0));
    }

    #[test]
    fn a_hanging_renderer_never_delays_paint_of_a_diagram() {
        use std::sync::{mpsc, Mutex};
        struct Hang(Mutex<mpsc::Receiver<()>>);
        impl Renderer for Hang {
            fn render(&self, _: ViewKey) -> Result<Bitmap, String> {
                let _ = self.0.lock().unwrap().recv();
                Err("released".into())
            }
        }
        let (release, gate) = mpsc::channel();
        let mut surface =
            ViewSurface::new(Arc::new(Hang(Mutex::new(gate))), 1024, Arc::new(|| {}));
        let key = ViewKey { content_hash: 1, width: 1, height: 1, dpi_milli: 1000 };
        let started = Instant::now();
        let slot = surface.slot(key);
        assert_eq!(slot, Slot::Loading);
        assert!(started.elapsed() < Duration::from_millis(500));
        drop(release);
    }
}
