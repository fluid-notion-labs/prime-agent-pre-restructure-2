//! pa-merida: GPUI desktop client for prime-agent.
//!
//! One window: a project sidebar on the left, and the daemon-facing column
//! on the right, composed from the shared [`AppState`] (status bar +
//! settings menu, transcript view, composer). The wiring module keeps a
//! live daemon connection and drives app state; the sidebar reads its
//! forest from a locally owned chronicle-tree database; the composer edits
//! its own draft model and sends through the wiring's sink.

use gpui::prelude::*;
use gpui::{
    div, px, rgb, size, App, Bounds, Entity, Focusable, Point, Render, Window, WindowBounds,
    WindowOptions,
};
use gpui_platform::application;
use pa_daemon::socket::default_daemon_socket_path;

use pa_merida::app_state::AppState;
use pa_merida::composer::Composer;
use pa_merida::devforge;
use pa_merida::devforge_panel::DevforgePanel;
use pa_merida::project_tree::LocalChronicle;
use pa_merida::settings_menu::SettingsMenu;
use pa_merida::sidebar::SidebarView;
use pa_merida::status_bar::StatusBar;
use pa_merida::transcript_view::TranscriptView;
use pa_merida::wiring;

/// Palette: the root surface behind all regions.
const BG: u32 = 0x10_10_14;
const TEXT: u32 = 0xd8_d8_df;
/// Width of the whole left column (devforge panel + project forest),
/// matching `sidebar::SIDEBAR_WIDTH`.
const SIDEBAR_WIDTH: f32 = 240.0;

/// Root view: devforge panel + project sidebar left, daemon-facing
/// column right.
struct MeridaApp {
    devforge: Entity<DevforgePanel>,
    sidebar: Entity<SidebarView>,
    status_bar: Entity<StatusBar>,
    transcript: Entity<TranscriptView>,
    composer: Entity<Composer>,
    settings: Entity<SettingsMenu>,
}

impl Render for MeridaApp {
    fn render(&mut self, _window: &mut Window, _cx: &mut gpui::Context<Self>) -> impl IntoElement {
        div()
            .size_full()
            .flex()
            .bg(rgb(BG))
            .text_color(rgb(TEXT))
            // LEFT: devforge scenario panel (top), project forest below.
            .child(
                div()
                    .flex()
                    .flex_col()
                    .w(px(SIDEBAR_WIDTH))
                    .child(self.devforge.clone())
                    .child(div().flex_1().min_h_0().child(self.sidebar.clone())),
            )
            // RIGHT: the original single column, unchanged inside.
            .child(
                div()
                    .flex()
                    .flex_col()
                    .flex_1()
                    .min_w_0()
                    .child(
                        div()
                            .w_full()
                            .flex()
                            .items_start()
                            .child(self.status_bar.clone())
                            .child(self.settings.clone()),
                    )
                    .child(self.transcript.clone())
                    .child(self.composer.clone()),
            )
    }
}

fn main() {
    // The wiring runs its tokio futures (connect, hello, event stream) on
    // this runtime; UI updates cross into gpui through a channel.
    let runtime = tokio::runtime::Builder::new_multi_thread()
        .enable_all()
        .build()
        .expect("pa-merida: tokio runtime");
    // The gpui app closure is dropped right after startup: hand it a handle
    // clone, never the runtime itself (dropping the runtime would kill the
    // wiring futures the moment the window opens).
    let runtime_handle = runtime.handle().clone();
    let socket_path = default_daemon_socket_path();

    let app = move |cx: &mut App| {
        // Kit init (theme, keymaps, component globals) before any window
        // opens; the theme is flipped to dark to match the fixed palette.
        gpui_kit::init(cx);
        gpui_kit::component::Theme::change(gpui_kit::component::ThemeMode::Dark, None, cx);
        let bounds = Bounds {
            origin: Point::default(),
            size: size(px(900.0), px(640.0)),
        };
        cx.open_window(
            WindowOptions {
                window_bounds: Some(WindowBounds::Windowed(bounds)),
                ..Default::default()
            },
            |window, cx| {
                // Devforge bridge: the scenario root is this workspace
                // (compile-time anchor, same rule as the sidebar db).
                let merida_root =
                    std::path::PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../..");
                let (devforge_handle, mut devforge_events, devforge_seam) =
                    devforge::launch(&runtime_handle, merida_root);
                let (sink, mut ui_rx) =
                    wiring::launch(&runtime_handle, socket_path.clone(), devforge_seam);
                let state = cx.new(|_| AppState::new(socket_path.display().to_string()));

                // Fold the devforge bridge's events into the panel.
                let devforge = cx.new(|_| DevforgePanel::new(devforge_handle.clone()));
                let pump_devforge = devforge.clone();
                cx.spawn(async move |cx| {
                    while let Some(event) = devforge_events.recv().await {
                        pump_devforge.update(cx, |panel, cx| {
                            panel.apply(event);
                            cx.notify();
                        });
                    }
                })
                .detach();

                // Drain the wiring's updates into app state.
                let pump_state = state.clone();
                cx.spawn(async move |cx| {
                    while let Some(update) = ui_rx.recv().await {
                        pump_state.update(cx, |state, cx| {
                            state.apply_update(update, &mut || cx.notify());
                        });
                    }
                })
                .detach();

                // The sidebar owns a chronicle-tree database under the
                // crate-local tmp/ directory (created on first run), seeded
                // with the demo project through the op builder. The path is
                // anchored to the crate root (compile time) so the cwd the
                // app is launched from cannot fork the database into a
                // second, surprise seed.
                let mut sidebar_db = std::path::PathBuf::from(env!("CARGO_MANIFEST_DIR"));
                sidebar_db.push("tmp/merida-sidebar.db");
                let sidebar = cx.new(|cx| {
                    let store = LocalChronicle::open_or_seed(&sidebar_db)
                            .expect("opening or seeding the sidebar db");
                    SidebarView::new(&store, cx).expect("building the project sidebar")
                });

                let status_bar = cx.new(|_| StatusBar::new(state.clone()));
                let transcript = cx.new(|_| TranscriptView::new(state.clone()));
                let composer = cx.new(|cx| Composer::new(state.clone(), Box::new(sink), cx));
                let settings = cx.new(|_| SettingsMenu::new());
                window.focus(&composer.focus_handle(cx), cx);
                cx.new(|_| MeridaApp {
                    devforge,
                    sidebar,
                    status_bar,
                    transcript,
                    composer,
                    settings,
                })
            },
        )
        .expect("pa-merida: failed to open window");
        // Devforge ready_when anchor for the `run` profile.
        println!("pa-merida ready");
        cx.activate(true);
    };
    // Kit icons render blank unless the app registers an asset source.
    application().with_assets(gpui_kit::assets::Assets).run(app);
}
