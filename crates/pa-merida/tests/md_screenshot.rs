//! Pixel check for `MdView` through gpui's headless wgpu renderer. Skips when
//! no GPU adapter is available. Set `MD_SCREENSHOT_OUT` to save the PNG.
#![cfg(debug_assertions)]

use std::collections::HashSet;
use std::sync::Arc;

use gpui::{px, size, AppContext, HeadlessAppContext};
use pa_merida::md_view::MdView;

const SAMPLE: &str = "# Heading one\n\nA paragraph with **bold**, *italic*, `code` and a [link](https://example.com).\n\n- first\n- second\n\n> quoted text\n\n```rust\nfn main() {}\n```\n";

#[test]
fn renders_a_non_blank_frame() {
    if gpui_platform::current_headless_renderer().is_none() {
        eprintln!("skipped: no GPU adapter for the headless renderer");
        return;
    }
    let text_system = gpui_platform::current_platform(true).text_system();
    let mut cx = HeadlessAppContext::with_platform(
        text_system,
        Arc::new(()),
        gpui_platform::current_headless_renderer,
    );
    let window = cx
        .open_window(size(px(480.0), px(360.0)), |_, cx| {
            cx.new(|_| MdView::new("shot", SAMPLE))
        })
        .expect("open window");
    cx.run_until_parked();
    let image = cx.capture_screenshot(window.into()).expect("screenshot");
    if let Ok(path) = std::env::var("MD_SCREENSHOT_OUT") {
        image.save(path).expect("save png");
    }
    let colors: HashSet<[u8; 4]> = image.pixels().map(|p| p.0).collect();
    assert!(
        image.width() >= 480 && image.height() >= 360,
        "{}x{}",
        image.width(),
        image.height()
    );
    assert!(
        colors.len() > 8,
        "frame looks blank: {} distinct colours",
        colors.len()
    );
    let blue_link_pixel = image.pixels().any(|p| p.0[2] > 200 && p.0[0] < 160);
    assert!(blue_link_pixel, "no link-coloured pixel");
}
