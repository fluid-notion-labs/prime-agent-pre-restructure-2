//! pa-merida: the pa-merida desktop client's daemon-facing core.
//!
//! The window layer (`main.rs`) composes the regions from these modules;
//! everything testable lives here.

pub mod app_state;
pub mod paths;
pub mod build_info;
pub mod composer;
pub mod current_model;
pub mod daemon_client;
#[cfg(debug_assertions)]
pub mod dev_relay;
pub mod demo_bar;
pub mod demos;
pub mod demo_screen;
pub mod devforge;
pub mod devforge_panel;
pub mod editing;
pub mod keymap;
pub mod md_view;
pub mod merida_app;
pub mod model_chooser;
pub mod model_chooser_view;
pub mod project_tree;
pub mod settings_menu;
pub mod sidebar;
pub mod spring_graph;
pub mod spring_layout;
pub mod spring_view;
pub mod status_bar;
pub mod task_item;
pub mod tasks_panel;
pub mod transcript;
pub mod transcript_view;
pub mod tree_model;
pub mod treemap;
pub mod treemap_view;
pub mod tree_view;
pub mod view_picker;
// Seam for the diagram and 3D views; consumers land in later branches.
#[allow(dead_code)]
mod view_surface;
pub mod wiring;

pub use daemon_client::{DaemonClient, DaemonEvent};
