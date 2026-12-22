//! pa-merida: the pa-merida desktop client's daemon-facing core.
//!
//! The window layer (`main.rs`) composes the regions from these modules;
//! everything testable lives here.

pub mod app_state;
pub mod build_info;
pub mod composer;
pub mod current_model;
pub mod daemon_client;
pub mod demo_bar;
pub mod demo_screen;
pub mod demos;
#[cfg(debug_assertions)]
pub mod dev_relay;
#[allow(dead_code)]
mod diagram;
pub mod devforge;
pub mod devforge_panel;
pub mod editing;
pub mod facet_indicator;
pub mod keymap;
pub mod md_view;
pub mod merida_app;
pub mod model_chooser;
pub mod model_chooser_view;
pub mod paths;
pub mod project_tree;
pub mod session_tree;
pub mod settings_menu;
pub mod sidebar;
pub mod spring_graph;
pub mod spring_layout;
pub mod spring_view;
pub mod status_bar;
pub mod synopsis_view;
pub mod task_item;
pub mod tasks_panel;
pub mod theme;
pub mod transcript;
pub mod transcript_view;
pub mod tree_model;
pub mod tree_view;
pub mod treemap;
pub mod treemap_view;
pub mod view_picker;
// Seam for the diagram and 3D views; consumers land in later branches.
#[allow(dead_code)]
mod view_surface;
pub mod wiring;

pub use daemon_client::{DaemonClient, DaemonEvent};
