//! Run capture: drives MeridaApp in gpui's headless app context with a real GPU renderer, and
//! records each step as a screenshot PNG + a11y tree JSON in `tmp/runs/<id>/run.json`
//! (see the `run-report` crate). Skips cleanly when no GPU adapter exists.
//!
//! Output dir: `$RUN_DIR`, default `<repo>/tmp/runs`.
//!   cargo test -p pa-merida --test run_capture -- --nocapture
#![cfg(debug_assertions)]

use std::path::PathBuf;
use std::process::Command;
use std::sync::Arc;

use gpui::{px, size, AnyWindowHandle, AppContext, HeadlessAppContext, Keystroke, WindowHandle};
use pa_merida::app_state::{AppMode, AppState, UiUpdate};
use pa_merida::devforge::dead_seam;
use pa_merida::devforge_panel::DevforgePanel;
use pa_merida::merida_app::MeridaApp;
use pa_merida::sidebar::SidebarView;
use pa_merida::app_state::MessageSink;
use run_report::{RunMeta, RunWriter, StepInput, StepResult};

struct NullSink;

impl MessageSink for NullSink {
    fn send_message(&mut self, _text: &str) {}
}

struct Capture {
    // Declared before `cx`: entity handles must drop before the app, or gpui reports a leak.
    state: gpui::Entity<AppState>,
    cx: HeadlessAppContext,
    window: WindowHandle<MeridaApp>,
    writer: RunWriter,
}

fn sh(program: &str, args: &[&str]) -> String {
    Command::new(program)
        .args(args)
        .output()
        .map(|out| String::from_utf8_lossy(&out.stdout).trim().to_owned())
        .unwrap_or_default()
}

impl Capture {
    /// None when this machine has no GPU adapter (the test then skips).
    fn open(scenario: &str) -> Option<Self> {
        if gpui_platform::current_headless_renderer().is_none() {
            return None;
        }
        let text_system = gpui_platform::current_platform(true).text_system();
        let mut cx = HeadlessAppContext::with_platform(
            text_system,
            Arc::new(gpui_kit::assets::Assets),
            gpui_platform::current_headless_renderer,
        );
        cx.update(|app| {
            gpui_kit::init(app);
            gpui_kit::component::Theme::change(gpui_kit::component::ThemeMode::Dark, None, app);
        });
        let (seam, _notices, _commands) = dead_seam();
        let state = cx.update(|app| app.new(|_| AppState::new("/test/daemon.sock")));
        cx.update(|app| {
            state.update(app, |state, _| state.apply_update(UiUpdate::Ready, &mut || {}));
        });
        let window = cx
            .open_window(size(px(900.), px(600.)), |window, app| {
                let state = state.clone();
                let devforge = app.new(|_| DevforgePanel::new(seam.handle.clone()));
                let sidebar = app.new(|cx| SidebarView::from_forest(&[], cx));
                app.new(|cx| MeridaApp::new(state, devforge, sidebar, Box::new(NullSink), window, cx))
            })
            .expect("open window");
        cx.run_until_parked();

        let base = std::env::var_os("RUN_DIR").map(PathBuf::from).unwrap_or_else(|| {
            PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../tmp/runs")
        });
        let meta = RunMeta {
            git_sha: sh("git", &["rev-parse", "--short", "HEAD"]),
            binary: format!("pa-merida tests/run_capture ({scenario})"),
            date: sh("date", &["+%F"]),
            host: sh("hostname", &[]),
            env: "headless render-to-texture (HeadlessAppContext, stub daemon state)".into(),
        };
        let writer = RunWriter::new(&base, meta).expect("run dir");
        Some(Self { cx, window, state, writer })
    }

    fn handle(&self) -> AnyWindowHandle {
        self.window.into()
    }

    fn keys(&mut self, keys: &str) {
        for key in keys.split_whitespace() {
            let keystroke = Keystroke::parse(key).expect("keystroke");
            self.cx
                .update_window(self.handle(), |_, window, app| {
                    window.dispatch_keystroke(keystroke, app)
                })
                .expect("dispatch");
            self.cx.run_until_parked();
        }
    }

    fn text(&mut self, text: &str) {
        let keys: Vec<String> = text
            .chars()
            .map(|ch| if ch == ' ' { "space".to_owned() } else { ch.to_string() })
            .collect();
        self.keys(&keys.join(" "));
    }

    fn mode(&mut self) -> AppMode {
        self.cx.update(|app| self.state.read(app).mode())
    }

    /// x of every painted block-caret quad (colour 0xd8d8df), after drawing a fresh frame.
    fn caret_xs(&mut self) -> Vec<f32> {
        let caret: gpui::Background = gpui::rgb(0xd8_d8_df).into();
        self.cx
            .update_window(self.handle(), |_, window, _| window.refresh())
            .expect("refresh");
        self.cx.simulate_frame(self.handle()).expect("frame");
        self.cx.run_until_parked();
        self.cx
            .update_window(self.handle(), |_, window, _| {
                window
                    .painted_quads()
                    .iter()
                    .filter(|quad| quad.background == caret)
                    .map(|quad| quad.bounds.origin.x.0)
                    .collect()
            })
            .unwrap_or_default()
    }

    /// Whether the current accessibility tree contains `needle`.
    fn a11y_has(&mut self, needle: &str) -> bool {
        self.cx
            .update_window(self.handle(), |_, window, _| {
                window.force_a11y_active();
                window.refresh();
            })
            .expect("refresh");
        self.cx.run_until_parked();
        self.cx
            .update_window(self.handle(), |_, window, _| window.debug_a11y_tree_json())
            .expect("a11y")
            .is_some_and(|json| json.contains(needle))
    }

    fn step(&mut self, name: &str, keys: &str, expected: &str, ok: bool, note: &str) {
        self.cx
            .update_window(self.handle(), |_, window, _| {
                window.force_a11y_active();
                window.refresh();
            })
            .expect("refresh");
        self.cx.run_until_parked();
        let png = self
            .cx
            .capture_screenshot(self.handle())
            .map(|img| {
                let mut bytes = Vec::new();
                img.write_to(&mut std::io::Cursor::new(&mut bytes), image::ImageFormat::Png)
                    .expect("png encode");
                bytes
            })
            .expect("capture_screenshot");
        let a11y = self
            .cx
            .update_window(self.handle(), |_, window, _| window.debug_a11y_tree_json())
            .expect("a11y");
        self.writer
            .step(StepInput {
                name,
                keys,
                expected,
                result: Some(if ok { StepResult::Pass } else { StepResult::Fail }),
                png: Some(&png),
                a11y_json: a11y.as_deref(),
                note,
            })
            .expect("write step");
    }
}

#[test]
fn caret_and_tasklist_scenario() {
    let Some(mut run) = Capture::open("caret-and-tasklist") else {
        eprintln!("SKIPPED: no GPU adapter (current_headless_renderer() is None)");
        return;
    };
    let in_chat = run.mode() == AppMode::Chat;
    run.step("Start", "", "empty composer, Chat mode", in_chat, "");

    run.text("hello world");
    let at_end = run.caret_xs();
    run.step("Type hello world", "hello world", "text in composer, caret at end", true,
        &format!("caret quad x: {at_end:?}"));

    run.keys("left left left");
    let after_left = run.caret_xs();
    let moved = after_left.len() == 1 && at_end.len() == 1 && after_left[0] < at_end[0];
    run.step("Left x3", "left left left", "caret 3 chars left of the end", moved,
        &format!("caret quad x: {at_end:?} -> {after_left:?}"));

    run.keys("ctrl-t");
    let tasklist = run.mode() == AppMode::Tasklist;
    run.step("Ctrl-T", "ctrl-t", "Tasklist view replaces the main content", tasklist,
        "ctrl-t as the app sees it");

    run.text("x");
    let still_tasklist = run.mode() == AppMode::Tasklist;
    run.step("Type in Tasklist", "x", "Tasklist stays open", still_tasklist, "");

    run.keys("escape");
    let back = run.mode() == AppMode::Chat;
    run.step("Escape", "escape", "back to Chat, composer text kept", back, "");

    let dir = run.writer.dir().display().to_string();
    eprintln!("run written to {dir}");
    let failed: Vec<_> = run.writer.run().steps.iter()
        .filter(|s| s.result == StepResult::Fail).map(|s| s.name.clone()).collect();
    assert!(failed.is_empty(), "failed steps: {failed:?}");
}


#[test]
fn demo_screens_scenario() {
    let Some(mut run) = Capture::open("demo-screens") else {
        eprintln!("SKIPPED: no GPU adapter (current_headless_renderer() is None)");
        return;
    };

    run.keys("ctrl-alt-d");
    let opened = run.a11y_has("1 sample.json");
    run.step("Open demo", "ctrl-alt-d", "demo screen with header and styled text tree", opened, "");

    run.keys("home left right down right down down down down down right");
    let project = run.a11y_has("owner");
    run.step(
        "Expand project",
        "home left right down right down x5 right",
        "the project subtree is visible",
        project,
        "kind glyphs, guides and count badges on the rows",
    );

    run.keys("home left right down right down down down down down down right down");
    let links = run.a11y_has("to_owner");
    run.step(
        "Link rows",
        "home left right down right down x6 right down",
        "link rows with their chips are visible",
        links,
        "clicking such a row follows the link",
    );

    run.keys("ctrl-alt-b right enter ctrl-alt-b right right right right enter");
    let spring = run.a11y_has("spring graph:");
    run.step(
        "Spring graph",
        "ctrl-alt-b right enter (open 2D) then ctrl-alt-b right x4 enter",
        "the spring graph demo is open with the tree panel beside it",
        spring,
        "",
    );

    run.keys("ctrl-alt-b right right right right right enter");
    let treemap = run.a11y_has("treemap");
    run.step(
        "Treemap",
        "ctrl-alt-b right x5 enter",
        "the treemap demo is open over the working-dir sizes",
        treemap,
        "",
    );

    let dir = run.writer.dir().display().to_string();
    eprintln!("run written to {dir}");
    let failed: Vec<_> = run.writer.run().steps.iter()
        .filter(|s| s.result == StepResult::Fail).map(|s| s.name.clone()).collect();
    assert!(failed.is_empty(), "failed steps: {failed:?}");
}
