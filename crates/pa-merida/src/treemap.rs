//! Treemap layout core for the 2D data surface. Pure geometry: no gpui, no
//! data provider. Squarified (Bruls, Huizing, van Wijk 2000) and slice-dice
//! splits, an inset, a weight dampener, and a level-of-detail cut that folds
//! small cells into one `+N` cell. Deterministic: ties break by input index.

/// Axis-aligned rectangle in layout units.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Rect {
    pub x: f64,
    pub y: f64,
    pub w: f64,
    pub h: f64,
}

impl Rect {
    pub const fn new(x: f64, y: f64, w: f64, h: f64) -> Self {
        Self { x, y, w, h }
    }

    pub fn area(&self) -> f64 {
        self.w * self.h
    }

    pub fn center(&self) -> (f64, f64) {
        (self.x + self.w / 2.0, self.y + self.h / 2.0)
    }

    /// Shrunk by `d` on every side; collapses to a zero-size rect at the centre.
    pub fn inset(&self, d: f64) -> Rect {
        let w = (self.w - 2.0 * d).max(0.0);
        let h = (self.h - 2.0 * d).max(0.0);
        Rect::new(
            self.x + (self.w - w) / 2.0,
            self.y + (self.h - h) / 2.0,
            w,
            h,
        )
    }
}

/// Split direction of a slice-dice level: `X` puts items side by side, `Y` stacks them.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Axis {
    X,
    Y,
}

impl Axis {
    pub fn other(self) -> Axis {
        match self {
            Axis::X => Axis::Y,
            Axis::Y => Axis::X,
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Algo {
    Squarify,
    SliceDice,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Options {
    pub algo: Algo,
    /// Margin kept inside a cell before its children are laid out.
    pub inset: f64,
    /// 0 = exact weights, 1 = every weight replaced by the mean.
    pub dampen: f64,
    /// Cells below this area fold into the `+N` cell.
    pub min_area: f64,
    /// Most cells per level (the `+N` cell counts) and in a whole nested layout.
    pub max_cells: usize,
    /// Levels laid out (1 = children of the root only).
    pub max_depth: usize,
}

/// What a placed cell stands for.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Slot {
    /// The input item with this index.
    Item(usize),
    /// `count` folded items with their summed weight.
    More { count: usize, weight: u64 },
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Placed {
    pub slot: Slot,
    pub rect: Rect,
}

fn sorted_desc(weights: &[f64]) -> Vec<usize> {
    let mut order: Vec<usize> = (0..weights.len()).collect();
    order.sort_by(|&a, &b| weights[b].total_cmp(&weights[a]).then(a.cmp(&b)));
    order
}

/// Areas proportional to `weights` summing to `area`; all-zero weights split equally.
fn areas(weights: &[f64], area: f64) -> Vec<f64> {
    let total: f64 = weights.iter().sum();
    if total > 0.0 {
        weights.iter().map(|w| w / total * area).collect()
    } else {
        vec![area / weights.len() as f64; weights.len()]
    }
}

/// Squarified layout. Returns one rect per weight, in input order, tiling `rect` exactly.
pub fn squarify(weights: &[f64], rect: Rect) -> Vec<Rect> {
    let n = weights.len();
    let mut out = vec![Rect::new(rect.x, rect.y, 0.0, 0.0); n];
    let area = areas(weights, rect.area());
    let order = sorted_desc(&area);
    let mut left = rect;
    let mut i = 0;
    while i < n {
        let side = left.w.min(left.h);
        let mut sum = area[order[i]];
        if side <= 0.0 || sum <= 0.0 {
            break; // nothing left to give area to; the rest stay zero-size
        }
        let worst = |sum: f64, first: f64, last: f64| {
            let s2 = side * side;
            (s2 * first / (sum * sum)).max(sum * sum / (s2 * last))
        };
        let first = sum;
        let mut best = worst(sum, first, area[order[i]]);
        let mut j = i + 1;
        while j < n {
            let next_sum = sum + area[order[j]];
            let next = worst(next_sum, first, area[order[j]]);
            if next > best {
                break;
            }
            sum = next_sum;
            best = next;
            j += 1;
        }
        let last_row = j == n;
        if left.w >= left.h {
            let col = if last_row { left.w } else { sum / left.h };
            let mut y = left.y;
            for (k, &idx) in order[i..j].iter().enumerate() {
                let h = if k == j - i - 1 {
                    left.y + left.h - y
                } else {
                    area[idx] / col
                };
                out[idx] = Rect::new(left.x, y, col, h);
                y += h;
            }
            left = Rect::new(left.x + col, left.y, left.w - col, left.h);
        } else {
            let row = if last_row { left.h } else { sum / left.w };
            let mut x = left.x;
            for (k, &idx) in order[i..j].iter().enumerate() {
                let w = if k == j - i - 1 {
                    left.x + left.w - x
                } else {
                    area[idx] / row
                };
                out[idx] = Rect::new(x, left.y, w, row);
                x += w;
            }
            left = Rect::new(left.x, left.y + row, left.w, left.h - row);
        }
        i = j;
    }
    out
}

/// Slice-dice: items in input order along `axis`. One rect per weight, tiling `rect` exactly.
pub fn slice_dice(weights: &[f64], rect: Rect, axis: Axis) -> Vec<Rect> {
    let area = areas(weights, rect.area());
    let n = weights.len();
    let mut cursor = 0.0;
    (0..n)
        .map(|i| {
            let share = if rect.area() > 0.0 {
                area[i] / rect.area()
            } else {
                1.0 / n as f64
            };
            let (start, len) = match axis {
                Axis::X => (rect.x, rect.w),
                Axis::Y => (rect.y, rect.h),
            };
            let from = start + cursor * len;
            cursor += share;
            let to = if i == n - 1 {
                start + len
            } else {
                start + cursor * len
            };
            match axis {
                Axis::X => Rect::new(from, rect.y, to - from, rect.h),
                Axis::Y => Rect::new(rect.x, from, rect.w, to - from),
            }
        })
        .collect()
}

fn dampened(weights: &[f64], d: f64) -> Vec<f64> {
    if d <= 0.0 || weights.is_empty() {
        return weights.to_vec();
    }
    let mean = weights.iter().sum::<f64>() / weights.len() as f64;
    weights.iter().map(|w| (1.0 - d) * w + d * mean).collect()
}

/// One level: the largest items that stay above `min_area` (at most `max_cells - 1`
/// when something folds), the rest as one `+N` cell. Kept items come in input order.
pub fn layout_level(weights: &[u64], rect: Rect, opts: &Options, axis: Axis) -> Vec<Placed> {
    let n = weights.len();
    if n == 0 {
        return Vec::new();
    }
    let exact: Vec<f64> = weights.iter().map(|&w| w as f64).collect();
    let order = sorted_desc(&exact);
    let share = areas(&exact, rect.area());
    let cap = opts.max_cells.max(1);
    let big = order
        .iter()
        .take_while(|&&i| share[i] >= opts.min_area)
        .count();
    let mut keep = n.min(cap).min(big);
    if keep < n {
        keep = keep.min(cap - 1);
    }
    let mut kept: Vec<usize> = order[..keep].to_vec();
    kept.sort_unstable();
    let tail = &order[keep..];
    let more_weight = tail.iter().fold(0u64, |s, &i| s.saturating_add(weights[i]));
    let mut slots: Vec<Slot> = kept.iter().map(|&i| Slot::Item(i)).collect();
    let mut ws: Vec<f64> = kept.iter().map(|&i| exact[i]).collect();
    if !tail.is_empty() {
        slots.push(Slot::More {
            count: tail.len(),
            weight: more_weight,
        });
        ws.push(more_weight as f64);
    }
    let ws = dampened(&ws, opts.dampen);
    let rects = match opts.algo {
        Algo::Squarify => squarify(&ws, rect),
        Algo::SliceDice => slice_dice(&ws, rect, axis),
    };
    slots
        .into_iter()
        .zip(rects)
        .map(|(slot, rect)| Placed { slot, rect })
        .collect()
}

/// A cell of a nested layout.
#[derive(Clone, Debug, PartialEq)]
pub struct Cell<K> {
    /// `None` for a `+N` cell.
    pub key: Option<K>,
    pub rect: Rect,
    /// 1 = child of the root.
    pub depth: usize,
    pub weight: u64,
    /// Items folded into a `+N` cell; 0 for a real item.
    pub folded: usize,
    /// Index in the returned list of the enclosing cell.
    pub parent: Option<usize>,
    /// Its own children were laid out inside it.
    pub opened: bool,
}

/// Nested layout below `root_key` inside `rect`, breadth first. `kids` lists the
/// children of a key with their weights. Stops at `max_depth`, at `max_cells`
/// cells in total, and when a cell is too small to hold children.
pub fn layout_nested<K: Clone>(
    rect: Rect,
    root_key: K,
    kids: &mut dyn FnMut(&K) -> Vec<(K, u64)>,
    opts: &Options,
) -> Vec<Cell<K>> {
    let mut cells: Vec<Cell<K>> = Vec::new();
    let mut queue = std::collections::VecDeque::new();
    queue.push_back((root_key, rect, 0usize, None::<usize>));
    while let Some((key, area, depth, parent)) = queue.pop_front() {
        if depth >= opts.max_depth {
            continue;
        }
        let children = kids(&key);
        if children.is_empty() {
            continue;
        }
        let axis = if depth % 2 == 0 { Axis::X } else { Axis::Y };
        let room = cells.len();
        let budget = Options {
            max_cells: opts.max_cells.saturating_sub(room).max(1),
            ..*opts
        };
        let weights: Vec<u64> = children.iter().map(|c| c.1).collect();
        let inner = if parent.is_some() {
            area.inset(opts.inset)
        } else {
            area
        };
        if let Some(p) = parent {
            cells[p].opened = true;
        }
        for placed in layout_level(&weights, inner, &budget, axis) {
            let index = cells.len();
            match placed.slot {
                Slot::Item(i) => {
                    let (child, weight) = children[i].clone();
                    cells.push(Cell {
                        key: Some(child.clone()),
                        rect: placed.rect,
                        depth: depth + 1,
                        weight,
                        folded: 0,
                        parent,
                        opened: false,
                    });
                    queue.push_back((child, placed.rect, depth + 1, Some(index)));
                }
                Slot::More { count, weight } => {
                    cells.push(Cell {
                        key: None,
                        rect: placed.rect,
                        depth: depth + 1,
                        weight,
                        folded: count,
                        parent,
                        opened: false,
                    });
                }
            }
        }
    }
    cells
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Dir {
    Left,
    Right,
    Up,
    Down,
}

/// The rect closest to `rects[from]` in direction `dir`, judged by centres.
pub fn neighbor(rects: &[Rect], from: usize, dir: Dir) -> Option<usize> {
    let (cx, cy) = rects.get(from)?.center();
    let mut best: Option<(f64, usize)> = None;
    for (j, r) in rects.iter().enumerate() {
        if j == from {
            continue;
        }
        let (x, y) = r.center();
        let (along, across) = match dir {
            Dir::Right => (x - cx, y - cy),
            Dir::Left => (cx - x, y - cy),
            Dir::Down => (y - cy, x - cx),
            Dir::Up => (cy - y, x - cx),
        };
        if along <= 1e-9 {
            continue;
        }
        let score = along + 2.0 * across.abs();
        if best.is_none_or(|(s, _)| score < s) {
            best = Some((score, j));
        }
    }
    best.map(|b| b.1)
}

#[cfg(test)]
mod tests {
    use super::*;

    const EPS: f64 = 1e-6;

    fn lcg_weights(seed: u64, n: usize) -> Vec<u64> {
        let mut s = seed;
        (0..n)
            .map(|_| {
                s = s
                    .wrapping_mul(6364136223846793005)
                    .wrapping_add(1442695040888963407);
                (s >> 40) % 1000
            })
            .collect()
    }

    fn overlap(a: &Rect, b: &Rect) -> f64 {
        let w = (a.x + a.w).min(b.x + b.w) - a.x.max(b.x);
        let h = (a.y + a.h).min(b.y + b.h) - a.y.max(b.y);
        if w > 1e-9 && h > 1e-9 {
            w * h
        } else {
            0.0
        }
    }

    fn assert_tiles(rects: &[Rect], parent: Rect) {
        let sum: f64 = rects.iter().map(Rect::area).sum();
        assert!(
            (sum - parent.area()).abs() <= EPS * parent.area().max(1.0),
            "area {sum} vs {}",
            parent.area()
        );
        for r in rects {
            assert!(
                r.x >= parent.x - EPS && r.y >= parent.y - EPS,
                "{r:?} outside"
            );
            assert!(
                r.x + r.w <= parent.x + parent.w + EPS && r.y + r.h <= parent.y + parent.h + EPS,
                "{r:?} outside"
            );
        }
        for (i, a) in rects.iter().enumerate() {
            for b in &rects[i + 1..] {
                assert!(overlap(a, b) <= EPS, "{a:?} overlaps {b:?}");
            }
        }
    }

    fn worst_ratio(rects: &[Rect]) -> f64 {
        rects
            .iter()
            .filter(|r| r.area() > 0.0)
            .map(|r| (r.w / r.h).max(r.h / r.w))
            .fold(1.0, f64::max)
    }

    fn opts() -> Options {
        Options {
            algo: Algo::Squarify,
            inset: 0.0,
            dampen: 0.0,
            min_area: 0.0,
            max_cells: usize::MAX,
            max_depth: 1,
        }
    }

    #[test]
    fn the_bruls_example_lays_out_to_known_rects() {
        let rects = squarify(
            &[6.0, 6.0, 4.0, 3.0, 2.0, 2.0, 1.0],
            Rect::new(0.0, 0.0, 6.0, 4.0),
        );
        let rounded: Vec<[f64; 4]> = rects
            .iter()
            .map(|r| [r.x, r.y, r.w, r.h].map(|v| (v * 1e4).round() / 1e4))
            .collect();
        assert_eq!(
            rounded,
            vec![
                [0.0, 0.0, 3.0, 2.0],
                [0.0, 2.0, 3.0, 2.0],
                [3.0, 0.0, 1.7143, 2.3333],
                [4.7143, 0.0, 1.2857, 2.3333],
                [3.0, 2.3333, 1.2, 1.6667],
                [4.2, 2.3333, 1.2, 1.6667],
                [5.4, 2.3333, 0.6, 1.6667],
            ]
        );
    }

    #[test]
    fn squarify_and_slice_dice_tile_the_parent_exactly() {
        for (seed, n) in [(1, 1), (2, 7), (3, 40), (4, 150)] {
            let weights: Vec<f64> = lcg_weights(seed, n).into_iter().map(|w| w as f64).collect();
            for parent in [
                Rect::new(0.0, 0.0, 800.0, 300.0),
                Rect::new(10.0, 20.0, 90.0, 700.0),
            ] {
                assert_tiles(&squarify(&weights, parent), parent);
                for axis in [Axis::X, Axis::Y] {
                    assert_tiles(&slice_dice(&weights, parent, axis), parent);
                }
            }
        }
    }

    #[test]
    fn squarify_has_better_worst_aspect_than_slice_dice() {
        let weights: Vec<f64> = (1..=30).map(|w| w as f64).collect();
        let parent = Rect::new(0.0, 0.0, 800.0, 500.0);
        let squared = worst_ratio(&squarify(&weights, parent));
        let sliced = worst_ratio(&slice_dice(&weights, parent, Axis::X));
        assert!(
            squared < 3.0 && squared * 10.0 < sliced,
            "squarify {squared}, slice-dice {sliced}"
        );
    }

    #[test]
    fn slice_dice_keeps_input_order_and_ties_break_by_index() {
        let rects = slice_dice(&[1.0, 1.0, 2.0], Rect::new(0.0, 0.0, 4.0, 1.0), Axis::X);
        assert_eq!(
            rects,
            vec![
                Rect::new(0.0, 0.0, 1.0, 1.0),
                Rect::new(1.0, 0.0, 1.0, 1.0),
                Rect::new(2.0, 0.0, 2.0, 1.0)
            ]
        );
        let weights = vec![5.0; 9];
        let parent = Rect::new(0.0, 0.0, 90.0, 60.0);
        assert_eq!(squarify(&weights, parent), squarify(&weights, parent));
    }

    #[test]
    fn layouts_at_any_size_cover_exactly_that_rect_and_stay_inside() {
        let weights = lcg_weights(5, 60);
        for (w, h) in [
            (500.0, 300.0),
            (1000.0, 600.0),
            (2000.0, 400.0),
            (100.0, 100.0),
            (41.0, 900.0),
        ] {
            let parent = Rect::new(0.0, 0.0, w, h);
            for algo in [Algo::Squarify, Algo::SliceDice] {
                let placed = layout_level(&weights, parent, &Options { algo, ..opts() }, Axis::X);
                assert_tiles(&placed.iter().map(|p| p.rect).collect::<Vec<_>>(), parent);
            }
        }
    }

    #[test]
    fn zero_weights_get_no_area_and_all_zero_splits_equally() {
        let parent = Rect::new(0.0, 0.0, 100.0, 50.0);
        let mixed = squarify(&[3.0, 0.0, 1.0, 0.0], parent);
        assert_tiles(&mixed, parent);
        assert_eq!((mixed[1].area(), mixed[3].area()), (0.0, 0.0));
        let equal = squarify(&[0.0, 0.0, 0.0, 0.0], parent);
        assert_tiles(&equal, parent);
        assert!(equal.iter().all(|r| (r.area() - 1250.0).abs() < EPS));
        assert_eq!(squarify(&[], parent), Vec::<Rect>::new());
    }

    #[test]
    fn level_folds_small_cells_into_one_plus_n_cell() {
        let parent = Rect::new(0.0, 0.0, 100.0, 100.0);
        let all_small = layout_level(
            &[1; 1000],
            parent,
            &Options {
                min_area: 50.0,
                ..opts()
            },
            Axis::X,
        );
        assert_eq!(
            all_small,
            vec![Placed {
                slot: Slot::More {
                    count: 1000,
                    weight: 1000
                },
                rect: parent
            }]
        );
        let capped = layout_level(
            &[1; 50],
            parent,
            &Options {
                max_cells: 10,
                ..opts()
            },
            Axis::X,
        );
        assert_eq!(capped.len(), 10);
        assert_eq!(
            capped[9].slot,
            Slot::More {
                count: 41,
                weight: 41
            }
        );
        assert_tiles(&capped.iter().map(|p| p.rect).collect::<Vec<_>>(), parent);
    }

    #[test]
    fn level_keeps_the_big_items_in_input_order() {
        let parent = Rect::new(0.0, 0.0, 100.0, 100.0);
        let placed = layout_level(
            &[1, 90, 1, 8],
            parent,
            &Options {
                min_area: 500.0,
                ..opts()
            },
            Axis::X,
        );
        let slots: Vec<Slot> = placed.iter().map(|p| p.slot).collect();
        assert_eq!(
            slots,
            vec![
                Slot::Item(1),
                Slot::Item(3),
                Slot::More {
                    count: 2,
                    weight: 2
                }
            ]
        );
    }

    #[test]
    fn dampening_pulls_areas_toward_the_mean() {
        let parent = Rect::new(0.0, 0.0, 100.0, 100.0);
        let plain = layout_level(&[90, 10], parent, &opts(), Axis::X);
        let damp = layout_level(
            &[90, 10],
            parent,
            &Options {
                dampen: 0.5,
                ..opts()
            },
            Axis::X,
        );
        assert!((plain[0].rect.area() - 9000.0).abs() < EPS);
        assert!((damp[0].rect.area() - 7000.0).abs() < EPS);
    }

    #[test]
    fn nested_children_tile_the_inset_parent_and_depth_is_limited() {
        // key = (level, index); every non-leaf has 4 children of weight 1..=4.
        let mut kids = |k: &(u32, u32)| -> Vec<((u32, u32), u64)> {
            if k.0 >= 3 {
                Vec::new()
            } else {
                (1..=4).map(|w| ((k.0 + 1, w), u64::from(w))).collect()
            }
        };
        let root = Rect::new(0.0, 0.0, 400.0, 300.0);
        let o = Options {
            inset: 3.0,
            max_depth: 2,
            ..opts()
        };
        let cells = layout_nested(root, (0, 0), &mut kids, &o);
        assert_eq!(cells.len(), 4 + 16);
        assert_eq!(cells.iter().filter(|c| c.opened).count(), 4);
        let top: Vec<Rect> = cells
            .iter()
            .filter(|c| c.depth == 1)
            .map(|c| c.rect)
            .collect();
        assert_tiles(&top, root);
        for (i, c) in cells.iter().enumerate().filter(|(_, c)| c.depth == 1) {
            let inner: Vec<Rect> = cells
                .iter()
                .filter(|d| d.parent == Some(i))
                .map(|d| d.rect)
                .collect();
            assert_tiles(&inner, c.rect.inset(3.0));
        }
        let capped = layout_nested(
            root,
            (0, 0),
            &mut kids,
            &Options {
                max_cells: 6,
                max_depth: 3,
                ..o
            },
        );
        assert!(capped.len() <= 6 + 4, "{}", capped.len());
    }

    #[test]
    fn a_million_items_fold_to_the_cell_cap_fast() {
        let weights = lcg_weights(9, 1_000_000);
        let parent = Rect::new(0.0, 0.0, 1600.0, 900.0);
        let start = std::time::Instant::now();
        let placed = layout_level(
            &weights,
            parent,
            &Options {
                min_area: 16.0,
                max_cells: 500,
                ..opts()
            },
            Axis::X,
        );
        let took = start.elapsed();
        assert!(placed.len() <= 500, "{}", placed.len());
        assert!(matches!(
            placed.last().map(|p| p.slot),
            Some(Slot::More { .. })
        ));
        assert_tiles(&placed.iter().map(|p| p.rect).collect::<Vec<_>>(), parent);
        assert!(took.as_secs() < 10, "{took:?}");
    }

    #[test]
    fn neighbor_picks_the_closest_cell_in_the_direction() {
        let rects = squarify(&[4.0, 2.0, 2.0, 1.0], Rect::new(0.0, 0.0, 8.0, 4.0));
        assert_eq!(neighbor(&rects, 0, Dir::Left), None);
        let right = neighbor(&rects, 0, Dir::Right).expect("a cell to the right");
        assert_eq!(neighbor(&rects, right, Dir::Left), Some(0));
    }
}
