//! Force-directed layout core (Fruchterman-Reingold): springs along edges,
//! repulsion between all pairs, cooling temperature. Pure, no gpui, no
//! randomness except a fixed-seed generator, so one graph gives one layout.
//! Quadratic per step: meant for small graphs (the node cap is ~300).

use crate::spring_graph::Graph;

/// Node radius in layout units.
pub const NODE_RADIUS: f64 = 8.0;
/// Ideal edge length.
const REST: f64 = 48.0;
const GAP: f64 = 4.0;
const COOLING: f64 = 0.97;
const FROZEN: f64 = 0.05;
const SEED: u64 = 0x5eed_5eed_5eed_5eed;

pub struct Layout {
    pos: Vec<[f64; 2]>,
    edges: Vec<(usize, usize)>,
    pinned: Option<usize>,
    temp: f64,
}

/// SplitMix64: tiny, fixed, good enough for the starting jitter.
fn next_unit(state: &mut u64) -> f64 {
    *state = state.wrapping_add(0x9e37_79b9_7f4a_7c15);
    let mut z = *state;
    z = (z ^ (z >> 30)).wrapping_mul(0xbf58_476d_1ce4_e5b9);
    z = (z ^ (z >> 27)).wrapping_mul(0x94d0_49bb_1331_11eb);
    ((z ^ (z >> 31)) >> 11) as f64 / (1u64 << 53) as f64
}

impl Layout {
    /// Start on a spiral with seeded jitter, then settle.
    pub fn new(graph: &Graph) -> Self {
        let mut state = SEED;
        let pos = (0..graph.nodes.len())
            .map(|i| {
                let angle = i as f64 * 2.399_963 + next_unit(&mut state);
                let radius = REST * (i as f64).sqrt() * 0.6 + next_unit(&mut state);
                [radius * angle.cos(), radius * angle.sin()]
            })
            .collect();
        let edges = graph.edges.iter().map(|e| (e.from, e.to)).collect();
        let mut layout = Self { pos, edges, pinned: None, temp: REST };
        layout.settle(1000);
        layout
    }

    pub fn positions(&self) -> &[[f64; 2]] {
        &self.pos
    }

    /// Fix `node` at the origin and reheat gently so the rest re-settles around it.
    pub fn pin(&mut self, node: Option<usize>) {
        self.pinned = node;
        if let Some(i) = node {
            self.pos[i] = [0.0, 0.0];
        }
        self.temp = REST / 3.0;
        self.settle(1000);
    }

    /// One cooling step. Returns the largest displacement.
    pub fn step(&mut self) -> f64 {
        let n = self.pos.len();
        let mut disp = vec![[0.0f64; 2]; n];
        for i in 0..n {
            for j in (i + 1)..n {
                let (dx, dy, dist) = self.delta(i, j);
                let force = REST * REST / dist;
                let (fx, fy) = (dx / dist * force, dy / dist * force);
                disp[i][0] += fx;
                disp[i][1] += fy;
                disp[j][0] -= fx;
                disp[j][1] -= fy;
            }
        }
        for &(a, b) in &self.edges {
            let (dx, dy, dist) = self.delta(a, b);
            let force = dist * dist / REST;
            let (fx, fy) = (dx / dist * force, dy / dist * force);
            disp[a][0] -= fx;
            disp[a][1] -= fy;
            disp[b][0] += fx;
            disp[b][1] += fy;
        }
        let mut largest = 0.0f64;
        for (i, d) in disp.iter().enumerate() {
            if self.pinned == Some(i) {
                continue;
            }
            let len = d[0].hypot(d[1]);
            if len > 0.0 {
                let step = len.min(self.temp);
                self.pos[i][0] += d[0] / len * step;
                self.pos[i][1] += d[1] / len * step;
                largest = largest.max(step);
            }
        }
        self.temp *= COOLING;
        largest
    }

    /// Cool until frozen, then push overlapping nodes apart. Returns steps used.
    pub fn settle(&mut self, max_steps: usize) -> usize {
        let mut steps = 0;
        while steps < max_steps && self.temp > FROZEN {
            self.step();
            steps += 1;
        }
        self.separate();
        steps
    }

    /// Smallest centre distance between two nodes.
    pub fn min_distance(&self) -> f64 {
        let n = self.pos.len();
        (0..n)
            .flat_map(|i| ((i + 1)..n).map(move |j| (i, j)))
            .map(|(i, j)| self.delta(i, j).2)
            .fold(f64::INFINITY, f64::min)
    }

    fn delta(&self, i: usize, j: usize) -> (f64, f64, f64) {
        let (mut dx, mut dy) = (self.pos[i][0] - self.pos[j][0], self.pos[i][1] - self.pos[j][1]);
        let mut dist = dx.hypot(dy);
        if dist < 1e-6 {
            // Same spot: split along an index-derived direction.
            let angle = (i * 31 + j) as f64;
            (dx, dy, dist) = (angle.cos() * 1e-3, angle.sin() * 1e-3, 1e-3);
        }
        (dx, dy, dist)
    }

    fn separate(&mut self) {
        let min = 2.0 * NODE_RADIUS + GAP;
        let n = self.pos.len();
        for _ in 0..200 {
            let mut moved = false;
            for i in 0..n {
                for j in (i + 1)..n {
                    let (dx, dy, dist) = self.delta(i, j);
                    if dist >= min {
                        continue;
                    }
                    moved = true;
                    let push = (min - dist) / 2.0 + 1e-3;
                    let (ux, uy) = (dx / dist * push, dy / dist * push);
                    let (move_i, move_j) = match (self.pinned == Some(i), self.pinned == Some(j)) {
                        (true, _) => (0.0, 2.0),
                        (_, true) => (2.0, 0.0),
                        _ => (1.0, 1.0),
                    };
                    self.pos[i][0] += ux * move_i;
                    self.pos[i][1] += uy * move_i;
                    self.pos[j][0] -= ux * move_j;
                    self.pos[j][1] -= uy * move_j;
                }
            }
            if !moved {
                break;
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::tree_model::JsonProvider;
    use serde_json::json;

    fn graph(cap: usize) -> Graph {
        let items: Vec<serde_json::Value> = (0..40).map(|i| json!({"k": i, "v": [i, i + 1]})).collect();
        Graph::from_provider(&JsonProvider::new(json!({"items": items, "link": "#/items/3"})), cap)
    }

    #[test]
    fn layout_is_deterministic() {
        let g = graph(300);
        assert_eq!(Layout::new(&g).positions(), Layout::new(&g).positions());
    }

    #[test]
    fn layout_settles_and_nodes_do_not_overlap() {
        let g = graph(300);
        let mut layout = Layout::new(&g);
        assert!(g.nodes.len() > 100, "nodes: {}", g.nodes.len());
        assert!(layout.step() < FROZEN * 2.0, "still moving");
        assert!(layout.min_distance() >= 2.0 * NODE_RADIUS, "overlap: {}", layout.min_distance());
    }

    #[test]
    fn pinned_node_sits_at_the_origin_and_stays() {
        let g = graph(300);
        let mut layout = Layout::new(&g);
        layout.pin(Some(5));
        assert_eq!(layout.positions()[5], [0.0, 0.0]);
        assert!(layout.min_distance() >= 2.0 * NODE_RADIUS);
    }
}
