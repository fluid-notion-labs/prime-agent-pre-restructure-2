//! pa-merida: GPUI desktop client for prime-agent.
//!
//! One window, two modes:
//! - **Chat** (default): project sidebar left, daemon-facing column right.
//! - **Tasklist** (ctrl-t): full-screen task view replacing the main content.
//!
//! The [`AppState`] owns the current mode; [`Composer`] forwards ctrl-t to it
//! via the keymap.

use gpui::prelude::*;
use gpui::{px, size, App, Bounds, Focusable, Point, WindowBounds, WindowOptions};
use gpui_platform::application;
use pa_daemon::socket::resolve_daemon_socket_path;

use pa_merida::app_state::AppState;
use pa_merida::build_info::BuildInfo;
use pa_merida::devforge;
use pa_merida::devforge_panel::DevforgePanel;
use pa_merida::md_view::MdView;
use pa_merida::merida_app::MeridaApp;
use pa_merida::paths;
use pa_merida::project_tree::LocalChronicle;
use pa_merida::sidebar::SidebarView;
use pa_merida::wiring;

/// Parse `--project <path>` from argv; default to the current working directory.
fn project_root() -> std::path::PathBuf {
    let args: Vec<String> = std::env::args().collect();
    let pos = args.iter().position(|a| a == "--project");
    if let Some(i) = pos {
        if let Some(p) = args.get(i + 1) {
            return std::path::PathBuf::from(p);
        }
    }
    std::env::current_dir().expect("pa-merida: cannot read current directory")
}

/// Parse `--daemon-socket <path>` from argv; `None` when the flag is absent.
///
/// When absent, [`resolve_daemon_socket_path`] falls back to
/// `PRIME_AGENT_DAEMON_SOCKET` and then the per-user default.
fn daemon_socket_arg() -> Option<String> {
    let args: Vec<String> = std::env::args().collect();
    let pos = args.iter().position(|a| a == "--daemon-socket")?;
    args.get(pos + 1).cloned()
}

/// Parse `--md <file>` from argv: open the markdown viewer on that file instead of the app.
fn md_file_arg() -> Option<std::path::PathBuf> {
    let args: Vec<String> = std::env::args().collect();
    let pos = args.iter().position(|a| a == "--md")?;
    args.get(pos + 1).map(std::path::PathBuf::from)
}

/// `--tree <file.json>` (or env `PA_MERIDA_TREE`): load a JSON file into the tree view.
fn tree_arg() -> Option<(String, serde_json::Value)> {
    let args: Vec<String> = std::env::args().collect();
    let path = args
        .iter()
        .position(|a| a == "--tree")
        .and_then(|i| args.get(i + 1).cloned())
        .or_else(|| std::env::var("PA_MERIDA_TREE").ok())?;
    let text = std::fs::read_to_string(&path)
        .unwrap_or_else(|e| { eprintln!("pa-merida: cannot read {path}: {e}"); std::process::exit(1) });
    let value = serde_json::from_str(&text)
        .unwrap_or_else(|e| { eprintln!("pa-merida: {path} is not JSON: {e}"); std::process::exit(1) });
    Some((path, value))
}

fn main() {
    let runtime = tokio::runtime::Builder::new_multi_thread()
        .enable_all()
        .build()
        .expect("pa-merida: tokio runtime");
    let runtime_handle = runtime.handle().clone();
    let socket_path = resolve_daemon_socket_path(daemon_socket_arg().as_deref());

    let app = move |cx: &mut App| {
        if let Some(path) = md_file_arg() {
            let view = MdView::from_file(&path).unwrap_or_else(|e| {
                eprintln!("pa-merida: cannot read {}: {e}", path.display());
                std::process::exit(1);
            });
            cx.open_window(WindowOptions::default(), |window, cx| {
                let view = cx.new(|_| view);
                let handle = view.focus_handle(cx);
                window.focus(&handle, cx);
                view
            })
            .expect("pa-merida: failed to open window");
            cx.activate(true);
            return;
        }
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
                    let merida_root = project_root();
                    let (devforge_handle, mut devforge_events, devforge_seam) =
                        devforge::launch(&runtime_handle, merida_root);
                    let (sink, mut ui_rx) =
                        wiring::launch(&runtime_handle, socket_path.clone(), devforge_seam);
                    let state = cx.new(|_| {
                        let mut state = AppState::new(socket_path.display().to_string());
                        state.set_build(BuildInfo::load_next_to_exe());
                        state
                    });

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

                    let merida_state = paths::merida_state_dir().unwrap_or_else(|e| {
                        eprintln!("pa-merida: {e}");
                        std::process::exit(1);
                    });
                    std::fs::create_dir_all(&merida_state).unwrap_or_else(|e| {
                        eprintln!("pa-merida: cannot create state dir {}: {e}", merida_state.display());
                        std::process::exit(1);
                    });
                    let sidebar_db = paths::sidebar_db_path(&merida_state);
                    let sidebar = cx.new(|cx| {
                        let store = LocalChronicle::open_or_seed(&sidebar_db)
                            .expect("opening or seeding the sidebar db");
                        SidebarView::new(&store, cx).expect("building the project sidebar")
                    });

                    let tree = tree_arg();
                    cx.new(|cx| {
                        let mut app =
                            MeridaApp::new(state, devforge, sidebar, Box::new(sink), window, cx);
                        if let Some((path, value)) = tree {
                            app.load_tree(&path, value, true, window, cx);
                        }
                        app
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
