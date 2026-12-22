//! Shared view surface seam for the 2D diagram view and the later 3D view.
//!
//! A view produces a bitmap off the paint path (a [`Renderer`] runs on a
//! worker thread). Paint only ever reads [`ViewSurface::slot`], which never
//! blocks: it returns `Loading`, `Ready(bitmap)` or `Failed(message)`.
//! Finished bitmaps live in a byte-budgeted LRU [`TextureCache`] keyed by
//! content hash + pixel size + dpi, so a bitmap is rendered once and the
//! window layer uploads it once and reuses the handle across frames.
//! A static view redraws only when [`ViewSurface::poll`] reports a change.
//! Full contract: `explorations/research/merida-views/contract.md`.

use std::collections::{HashMap, HashSet, VecDeque};
use std::sync::mpsc::{self, Receiver, Sender};
use std::sync::Arc;

/// Pixel layout of every bitmap handed to the surface: 8-bit RGBA,
/// premultiplied alpha, row-major, no padding.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct Bitmap {
    pub(crate) width: u32,
    pub(crate) height: u32,
    pub(crate) pixels: Arc<[u8]>,
}

impl Bitmap {
    fn byte_len(&self) -> usize {
        self.pixels.len()
    }
}

/// Identity of one rendered bitmap. `dpi_milli` is the scale factor times 1000.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub(crate) struct ViewKey {
    pub(crate) content_hash: u64,
    pub(crate) width: u32,
    pub(crate) height: u32,
    pub(crate) dpi_milli: u32,
}

/// What paint sees for a key.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) enum Slot {
    Loading,
    Ready(Arc<Bitmap>),
    /// Render error, shown in place of the bitmap. Never a blank panel.
    Failed(String),
}

/// Produces the bitmap for a key. Implementations may be slow or hang: they
/// are only ever called on a worker thread, never from paint.
pub(crate) trait Renderer: Send + Sync + 'static {
    /// Render `key` to a bitmap of exactly `key.width` x `key.height`, or
    /// return a short human-readable error.
    fn render(&self, key: ViewKey) -> Result<Bitmap, String>;
}

/// LRU cache of bitmaps with a byte budget. A bitmap larger than the whole
/// budget is not stored.
#[derive(Debug)]
pub(crate) struct TextureCache {
    budget_bytes: usize,
    used_bytes: usize,
    entries: HashMap<ViewKey, Arc<Bitmap>>,
    /// Least recently used first.
    order: VecDeque<ViewKey>,
}

impl TextureCache {
    pub(crate) fn new(budget_bytes: usize) -> Self {
        Self {
            budget_bytes,
            used_bytes: 0,
            entries: HashMap::new(),
            order: VecDeque::new(),
        }
    }

    pub(crate) fn get(&mut self, key: ViewKey) -> Option<Arc<Bitmap>> {
        let bitmap = self.entries.get(&key)?.clone();
        self.touch(key);
        Some(bitmap)
    }

    pub(crate) fn insert(&mut self, key: ViewKey, bitmap: Arc<Bitmap>) {
        if bitmap.byte_len() > self.budget_bytes {
            return;
        }
        if let Some(old) = self.entries.insert(key, bitmap.clone()) {
            self.used_bytes -= old.byte_len();
        }
        self.used_bytes += bitmap.byte_len();
        self.touch(key);
        while self.used_bytes > self.budget_bytes {
            let Some(oldest) = self.order.pop_front() else {
                break;
            };
            if let Some(evicted) = self.entries.remove(&oldest) {
                self.used_bytes -= evicted.byte_len();
            }
        }
    }

    pub(crate) fn used_bytes(&self) -> usize {
        self.used_bytes
    }

    fn touch(&mut self, key: ViewKey) {
        self.order.retain(|k| *k != key);
        self.order.push_back(key);
    }
}

/// Pan and zoom of a surface, plus screen/content mapping for hit-testing.
#[derive(Debug, Clone, Copy, PartialEq)]
pub(crate) struct Viewport {
    pub(crate) pan_x: f32,
    pub(crate) pan_y: f32,
    pub(crate) zoom: f32,
}

impl Viewport {
    pub(crate) const MIN_ZOOM: f32 = 0.1;
    pub(crate) const MAX_ZOOM: f32 = 8.0;

    pub(crate) fn identity() -> Self {
        Self { pan_x: 0.0, pan_y: 0.0, zoom: 1.0 }
    }

    pub(crate) fn screen_to_content(self, x: f32, y: f32) -> (f32, f32) {
        ((x - self.pan_x) / self.zoom, (y - self.pan_y) / self.zoom)
    }

    /// Zoom by `factor` keeping the content point under `(x, y)` fixed.
    pub(crate) fn zoom_at(self, x: f32, y: f32, factor: f32) -> Self {
        let zoom = (self.zoom * factor).clamp(Self::MIN_ZOOM, Self::MAX_ZOOM);
        let (cx, cy) = self.screen_to_content(x, y);
        Self { pan_x: x - cx * zoom, pan_y: y - cy * zoom, zoom }
    }
}

/// A clickable region in content space. `id` is what click-to-reference
/// sends to the composer.
#[derive(Debug, Clone, PartialEq)]
pub(crate) struct HitTarget {
    pub(crate) id: String,
    pub(crate) x: f32,
    pub(crate) y: f32,
    pub(crate) w: f32,
    pub(crate) h: f32,
}

/// Id of the topmost (last listed) target under the screen point, if any.
pub(crate) fn hit_test<'a>(
    viewport: Viewport,
    targets: &'a [HitTarget],
    x: f32,
    y: f32,
) -> Option<&'a str> {
    let (cx, cy) = viewport.screen_to_content(x, y);
    targets
        .iter()
        .rev()
        .find(|t| cx >= t.x && cx < t.x + t.w && cy >= t.y && cy < t.y + t.h)
        .map(|t| t.id.as_str())
}

type Finished = (ViewKey, Result<Bitmap, String>);

/// Owns the cache, the renderer and the worker hand-off for one view.
pub(crate) struct ViewSurface {
    renderer: Arc<dyn Renderer>,
    cache: TextureCache,
    pending: HashSet<ViewKey>,
    failed: HashMap<ViewKey, String>,
    tx: Sender<Finished>,
    rx: Receiver<Finished>,
    on_ready: Arc<dyn Fn() + Send + Sync>,
}

impl ViewSurface {
    /// `on_ready` is called from the worker thread after a job finishes; the
    /// window layer uses it to schedule one redraw.
    pub(crate) fn new(
        renderer: Arc<dyn Renderer>,
        budget_bytes: usize,
        on_ready: Arc<dyn Fn() + Send + Sync>,
    ) -> Self {
        let (tx, rx) = mpsc::channel();
        Self {
            renderer,
            cache: TextureCache::new(budget_bytes),
            pending: HashSet::new(),
            failed: HashMap::new(),
            tx,
            rx,
            on_ready,
        }
    }

    /// Non-blocking. Returns the current state for `key` and starts a worker
    /// job when the key is neither cached, pending nor failed.
    pub(crate) fn slot(&mut self, key: ViewKey) -> Slot {
        if let Some(bitmap) = self.cache.get(key) {
            return Slot::Ready(bitmap);
        }
        if let Some(message) = self.failed.get(&key) {
            return Slot::Failed(message.clone());
        }
        if self.pending.insert(key) {
            let renderer = self.renderer.clone();
            let tx = self.tx.clone();
            let on_ready = self.on_ready.clone();
            std::thread::spawn(move || {
                let result = renderer.render(key);
                // The receiver is gone only when the surface was dropped.
                if tx.send((key, result)).is_ok() {
                    on_ready();
                }
            });
        }
        Slot::Loading
    }

    /// Move finished jobs into the cache. Returns true when something changed
    /// and the view needs one redraw.
    pub(crate) fn poll(&mut self) -> bool {
        let mut changed = false;
        while let Ok((key, result)) = self.rx.try_recv() {
            self.pending.remove(&key);
            match result {
                Ok(bitmap) => self.cache.insert(key, Arc::new(bitmap)),
                Err(message) => {
                    self.failed.insert(key, message);
                }
            }
            changed = true;
        }
        changed
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::atomic::{AtomicUsize, Ordering};
    use std::sync::Mutex;
    use std::time::{Duration, Instant};

    fn key(hash: u64) -> ViewKey {
        ViewKey { content_hash: hash, width: 2, height: 2, dpi_milli: 1000 }
    }

    fn bitmap(fill: u8) -> Bitmap {
        Bitmap { width: 2, height: 2, pixels: vec![fill; 16].into() }
    }

    struct CountingRenderer(AtomicUsize);
    impl Renderer for CountingRenderer {
        fn render(&self, key: ViewKey) -> Result<Bitmap, String> {
            self.0.fetch_add(1, Ordering::SeqCst);
            if key.content_hash == 0 {
                return Err("bad diagram".to_string());
            }
            Ok(bitmap(key.content_hash as u8))
        }
    }

    /// Blocks inside `render` until the test drops the sender.
    struct HangingRenderer(Mutex<Receiver<()>>);
    impl Renderer for HangingRenderer {
        fn render(&self, _key: ViewKey) -> Result<Bitmap, String> {
            let _ = self.0.lock().unwrap().recv();
            Ok(bitmap(7))
        }
    }

    fn wait_for_change(surface: &mut ViewSurface) {
        let deadline = Instant::now() + Duration::from_secs(5);
        while !surface.poll() {
            assert!(Instant::now() < deadline, "worker never finished");
            std::thread::yield_now();
        }
    }

    #[test]
    fn a_hanging_renderer_never_delays_paint() {
        let (release, gate) = mpsc::channel();
        let mut surface = ViewSurface::new(
            Arc::new(HangingRenderer(Mutex::new(gate))),
            1024,
            Arc::new(|| {}),
        );
        let started = Instant::now();
        let first = surface.slot(key(1));
        let second = surface.slot(key(1));
        let polled = surface.poll();
        assert_eq!((first, second, polled), (Slot::Loading, Slot::Loading, false));
        assert!(started.elapsed() < Duration::from_millis(500));

        drop(release);
        wait_for_change(&mut surface);
        assert_eq!(surface.slot(key(1)), Slot::Ready(Arc::new(bitmap(7))));
    }

    #[test]
    fn a_key_renders_once_and_failure_is_shown_in_place() {
        let renderer = Arc::new(CountingRenderer(AtomicUsize::new(0)));
        let mut surface = ViewSurface::new(renderer.clone(), 1024, Arc::new(|| {}));
        assert_eq!(surface.slot(key(3)), Slot::Loading);
        assert_eq!(surface.slot(key(0)), Slot::Loading);
        while surface.pending.len() > 0 {
            wait_for_change(&mut surface);
        }
        assert_eq!(surface.slot(key(3)), Slot::Ready(Arc::new(bitmap(3))));
        assert_eq!(surface.slot(key(0)), Slot::Failed("bad diagram".to_string()));
        assert_eq!(renderer.0.load(Ordering::SeqCst), 2);
    }

    #[test]
    fn the_cache_evicts_least_recently_used_within_the_budget() {
        let mut cache = TextureCache::new(32);
        cache.insert(key(1), Arc::new(bitmap(1)));
        cache.insert(key(2), Arc::new(bitmap(2)));
        assert_eq!(cache.get(key(1)), Some(Arc::new(bitmap(1))));
        cache.insert(key(3), Arc::new(bitmap(3)));
        let held = (cache.get(key(1)), cache.get(key(2)), cache.get(key(3)));
        assert_eq!(
            (held, cache.used_bytes()),
            ((Some(Arc::new(bitmap(1))), None, Some(Arc::new(bitmap(3)))), 32)
        );
    }

    #[test]
    fn zoom_keeps_the_point_under_the_cursor_and_hits_the_top_target() {
        let zoomed = Viewport::identity().zoom_at(100.0, 50.0, 2.0);
        assert_eq!(zoomed, Viewport { pan_x: -100.0, pan_y: -50.0, zoom: 2.0 });
        let targets = vec![
            HitTarget { id: "a".into(), x: 0.0, y: 0.0, w: 200.0, h: 200.0 },
            HitTarget { id: "b".into(), x: 90.0, y: 40.0, w: 20.0, h: 20.0 },
        ];
        assert_eq!(hit_test(zoomed, &targets, 100.0, 50.0), Some("b"));
        assert_eq!(hit_test(zoomed, &targets, 0.0, 0.0), Some("a"));
        assert_eq!(hit_test(Viewport::identity(), &targets, 500.0, 500.0), None);
    }
}
