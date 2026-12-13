//! pa-merida: GPUI desktop client for prime-agent.
//!
//! One window, two modes:
//! - **Chat** (default): project sidebar left, daemon-facing column right.
//! - **Tasklist** (ctrl-t): full-screen task view replacing the main content.
//!
//! The [`AppState`] owns the current mode; [`Composer`] forwards ctrl-t to it
//! via the keymap.

use gpui::prelude::*;
use gpui::{
    div, px, rgb, size, App, Bounds, Entity, Focusable, Point, Render, Window, WindowBounds,
    WindowOptions,
};
use gpui_platform::application;
use pa_daemon::socket::default_daemon_socket_path;

use pa_merida::app_state::{AppMode, AppState};
use pa_merida::composer::Composer;
use pa_merida::devforge;
use pa_merida::devforge_panel::DevforgePanel;
use pa_merida::project_tree::LocalChronicle;
use pa_merida::settings_menu::SettingsMenu;
use pa_merida::sidebar::SidebarView;
use pa_merida::status_bar::StatusBar;
use pa_merida::tasks_panel::TasksPanel;
use pa_merida::transcript_view::TranscriptView;
use pa_merida::view_picker::ViewPicker;
use pa_merida::wiring;

/// Palette: the root surface behind all regions.
const BG: u32 = 0x10_10_14;
const TEXT: u32 = 0xd8_d8_df;
const TEXT_DIM: u32 = 0x9a_9a_a5;
/// Width of the whole left column (devforge panel + project forest),
/// matching `sidebar::SIDEBAR_WIDTH`.
const SIDEBAR_WIDTH: f32 = 240.0;

/// Root view: switches between chat layout and full-screen tasklist.
struct MeridaApp {
    state: Entity<AppState>,
    devforge: Entity<DevforgePanel>,
    sidebar: Entity<SidebarView>,
    status_bar: Entity<StatusBar>,
    transcript: Entity<TranscriptView>,
    composer: Entity<Composer>,
    settings: Entity<SettingsMenu>,
    tasks_panel: Entity<TasksPanel>,
    view_picker: Entity<ViewPicker>,
}

impl Render for MeridaApp {
    fn render(&mut self, _window: &mut Window, cx: &mut gpui::Context<Self>) -> impl IntoElement {
        let mode = self.state.read(cx).mode();
        let loading_hint = self.state.read(cx).loading_hint();

        match mode {
            AppMode::Chat | AppMode::ViewPicker => {
                let picker_open = mode == AppMode::ViewPicker;
                let mut right_col = div()
                    .relative()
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
                    .child(self.composer.clone());

                // Loading hint: shown while the daemon attaches.
                if let Some(hint) = loading_hint {
                    right_col = right_col.child(
                        div()
                            .px(px(12.0))
                            .py(px(4.0))
                            .text_color(rgb(TEXT_DIM))
                            .child(hint),
                    );
                }

                // View-picker overlay: floats on top when ctrl-p is active.
                if picker_open {
                    right_col = right_col.child(self.view_picker.clone());
                }

                div()
                    .size_full()
                    .flex()
                    .bg(rgb(BG))
                    .text_color(rgb(TEXT))
                    .child(
                        div()
                            .flex()
                            .flex_col()
                            .w(px(SIDEBAR_WIDTH))
                            .child(self.devforge.clone())
                            .child(div().flex_1().min_h_0().child(self.sidebar.clone())),
                    )
                    .child(right_col)
            }
            AppMode::Tasklist => {
                // Sync the tasks panel with current tasks on each render.
                let tasks = self.state.read(cx).tasks().to_vec();
                self.tasks_panel.update(cx, |panel, _| {
                    panel.update_tasks(tasks);
                });
                div()
                    .size_full()
                    .flex()
                    .flex_col()
                    .bg(rgb(BG))
                    .text_color(rgb(TEXT))
                    // Header bar: title + esc hint
                    .child(
                        div()
                            .flex()
                            .items_center()
                            .gap(px(16.0))
                            .px(px(16.0))
                            .py(px(8.0))
                            .bg(rgb(0x16_16_1b))
                            .child(div().text_color(rgb(TEXT)).child("tasks"))
                            .child(
                                div()
                                    .text_color(rgb(TEXT_DIM))
                                    .child("esc or ctrl-t to return"),
                            ),
                    )
                    .child(div().flex_1().min_h_0().child(self.tasks_panel.clone()))
            }
        }
    }
}

fn main() {
    let runtime = tokio::runtime::Builder::new_multi_thread()
        .enable_all()
        .build()
        .expect("pa-merida: tokio runtime");
    let runtime_handle = runtime.handle().clone();
    let socket_path = default_daemon_socket_path();

    let app = move |cx: &mut App| {
        gpui_kit::init(cx);
        gpui_kit::component::Theme::change(gpui_kit::component::ThemeMode::Dark, None, cx);
        let bounds = Bounds {
            origin: Point::default(),
            size: size(px(900.0), px(640.0)),
        };
        let window_handle = cx
            .open_window(
                WindowOptions {
                    window_bounds: Some(WindowBounds::Windowed(bounds)),
                    ..Default::default()
                },
                |window, cx| {
                    let merida_root =
                        std::path::PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../..");
                    let (devforge_handle, mut devforge_events, devforge_seam) =
                        devforge::launch(&runtime_handle, merida_root);
                    let (sink, mut ui_rx) =
                        wiring::launch(&runtime_handle, socket_path.clone(), devforge_seam);
                    let state = cx.new(|_| AppState::new(socket_path.display().to_string()));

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

                    let pump_state = state.clone();
                    cx.spawn(async move |cx| {
                        while let Some(update) = ui_rx.recv().await {
                            pump_state.update(cx, |state, cx| {
                                state.apply_update(update, &mut || cx.notify());
                            });
                        }
                    })
                    .detach();

                    let mut sidebar_db = std::path::PathBuf::from(env!("CARGO_MANIFEST_DIR"));
                    sidebar_db.push("tmp/merida-sidebar.db");
                    let sidebar = cx.new(|cx| {
                        let store = LocalChronicle::open_or_seed(&sidebar_db)
                            .expect("opening or seeding the sidebar db");
                        SidebarView::new(&store, cx).expect("building the project sidebar")
                    });

                    let status_bar = cx.new(|_| StatusBar::new(state.clone()));
                    let transcript = cx.new(|_| TranscriptView::new(state.clone()));
                    let settings = cx.new(|cx| SettingsMenu::new(cx));
                    let composer = cx.new(|cx| {
                        Composer::new(state.clone(), Box::new(sink), settings.clone(), cx)
                    });
                    // Wire return focus after both entities exist.
                    let composer_focus = composer.focus_handle(cx);
                    settings.update(cx, |s, _| s.set_return_focus(composer_focus));
                    let tasks_panel = cx.new(|_| TasksPanel::new());
                    let view_picker = cx.new(|_| ViewPicker::new(state.clone()));
                    window.focus(&composer.focus_handle(cx), cx);
                    cx.new(|_| MeridaApp {
                        state,
                        devforge,
                        sidebar,
                        status_bar,
                        transcript,
                        composer,
                        settings,
                        tasks_panel,
                        view_picker,
                    })
                },
            )
            .expect("pa-merida: failed to open window");
        #[cfg(debug_assertions)]
        pa_merida::dev_relay::spawn_pump(cx, window_handle);
        println!("pa-merida ready");
        cx.activate(true);
    };
    application().with_assets(gpui_kit::assets::Assets).run(app);
}
