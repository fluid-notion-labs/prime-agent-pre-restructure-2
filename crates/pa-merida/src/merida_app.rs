//! Root view: switches between the chat layout and the full-screen tasklist.

use gpui::prelude::*;
use gpui::{div, px, rgb, Entity, Focusable, KeyDownEvent, Render, Window};

use crate::app_state::{AppMode, AppState, MessageSink};
use crate::composer::Composer;
use crate::demo_bar::{BarEvent, DemoBar};
use crate::demo_screen::{CloseDemo, DemoScreen};
use crate::demos::{DemoId, TreeFile};
use crate::devforge_panel::DevforgePanel;
use crate::facet_indicator::FacetIndicator;
use crate::model_chooser_view::ModelChooserView;
use crate::session_tree::SessionTreeView;
use crate::settings_menu::SettingsMenu;
use crate::sidebar::SidebarView;
use crate::status_bar::StatusBar;
use crate::synopsis_view::SynopsisView;
use crate::tasks_panel::TasksPanel;
use crate::transcript_view::TranscriptView;
use crate::tree_view::{experimental_key, ExperimentalAction};
use crate::view_picker::ViewPicker;

/// Palette: the root surface behind all regions.
const BG: u32 = 0x10_10_14;
const TEXT: u32 = 0xd8_d8_df;
const TEXT_DIM: u32 = 0x9a_9a_a5;
/// Width of the whole left column (devforge panel + project forest),
/// matching `sidebar::SIDEBAR_WIDTH`.
const SIDEBAR_WIDTH: f32 = 240.0;

pub struct MeridaApp {
    state: Entity<AppState>,
    devforge: Entity<DevforgePanel>,
    sidebar: Entity<SidebarView>,
    status_bar: Entity<StatusBar>,
    transcript: Entity<TranscriptView>,
    composer: Entity<Composer>,
    settings: Entity<SettingsMenu>,
    tasks_panel: Entity<TasksPanel>,
    view_picker: Entity<ViewPicker>,
    model_chooser: Entity<ModelChooserView>,
    session_tree: Entity<SessionTreeView>,
    synopsis: Entity<SynopsisView>,
    facet_indicator: Entity<FacetIndicator>,
    /// Built on first ctrl-alt-d, or by `--tree <file>`.
    demo: Option<Entity<DemoScreen>>,
    /// Focus rule: while true the demo screen owns focus and the composer is not rendered.
    demo_open: bool,
    demo_bar: Entity<DemoBar>,
}

impl Render for MeridaApp {
    fn render(&mut self, _window: &mut Window, cx: &mut gpui::Context<Self>) -> impl IntoElement {
        let open = self.demo.as_ref().map(|d| d.read(cx).open());
        let demo_open = self.demo_open;
        self.demo_bar
            .update(cx, |bar, cx| bar.sync(demo_open, open, cx));
        let mode = self.state.read(cx).mode();
        let loading_hint = self.state.read(cx).loading_hint();

        let body = match (self.demo_open, self.demo.clone()) {
            (true, Some(tree)) => div().size_full().child(tree),
            _ => match mode {
                AppMode::Chat | AppMode::ViewPicker | AppMode::ModelChooser => {
                    let picker_open = mode == AppMode::ViewPicker;
                    let chooser_open = mode == AppMode::ModelChooser;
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
                        // Facet indicator strip below the status bar (S0: static segments).
                        .child(self.facet_indicator.clone())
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
                    if chooser_open {
                        right_col = right_col.child(self.model_chooser.clone());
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
                        // The composer owns the key handler (ctrl-t, esc) and focus.
                        // Keep it in the tree, zero-sized, so keys still reach it.
                        .child(
                            div()
                                .size_0()
                                .overflow_hidden()
                                .child(self.composer.clone()),
                        )
                }
                AppMode::SessionTree => {
                    div()
                        .size_full()
                        .flex()
                        .flex_col()
                        .bg(rgb(BG))
                        .text_color(rgb(TEXT))
                        .child(
                            div()
                                .flex()
                                .items_center()
                                .gap(px(16.0))
                                .px(px(16.0))
                                .py(px(8.0))
                                .bg(rgb(0x16_16_1b))
                                .child(div().text_color(rgb(TEXT)).child("session tree"))
                                .child(
                                    div()
                                        .text_color(rgb(TEXT_DIM))
                                        .child("esc or ctrl-shift-S to return"),
                                ),
                        )
                        .child(self.facet_indicator.clone())
                        .child(div().flex_1().min_h_0().child(self.session_tree.clone()))
                        // Composer stays in the tree (zero-sized) so keys reach it.
                        .child(
                            div()
                                .size_0()
                                .overflow_hidden()
                                .child(self.composer.clone()),
                        )
                }
                AppMode::Synopsis => div()
                    .size_full()
                    .flex()
                    .flex_col()
                    .bg(rgb(BG))
                    .text_color(rgb(TEXT))
                    .child(
                        div()
                            .flex()
                            .items_center()
                            .gap(px(16.0))
                            .px(px(16.0))
                            .py(px(8.0))
                            .bg(rgb(0x16_16_1b))
                            .child(div().text_color(rgb(TEXT)).child("synopsis"))
                            .child(
                                div()
                                    .text_color(rgb(TEXT_DIM))
                                    .child("esc or ctrl-shift-Y to return"),
                            ),
                    )
                    .child(self.facet_indicator.clone())
                    .child(div().flex_1().min_h_0().child(self.synopsis.clone()))
                    .child(
                        div()
                            .size_0()
                            .overflow_hidden()
                            .child(self.composer.clone()),
                    ),
            },
        };
        div()
            .size_full()
            .capture_key_down(cx.listener(|this, ev: &KeyDownEvent, window, cx| {
                match experimental_key(&ev.keystroke) {
                    Some(ExperimentalAction::ToggleTree) => {
                        this.toggle_demo(window, cx);
                        cx.stop_propagation();
                    }
                    Some(ExperimentalAction::FocusDemoBar) => {
                        if this.demo_open {
                            let first = this.demo_bar.focus_handle(cx);
                            window.focus(&first, cx);
                        }
                        cx.stop_propagation();
                    }
                    None => {}
                }
            }))
            .flex()
            .flex_col()
            .when(self.demo_open, |d| d.child(self.demo_bar.clone()))
            .child(div().flex_1().min_h_0().child(body))
    }
}

impl MeridaApp {
    /// `--tree <file>`: open the demo screen with `value` shown in place of the sample data.
    pub fn load_tree(
        &mut self,
        title: &str,
        value: serde_json::Value,
        window: &mut Window,
        cx: &mut gpui::Context<Self>,
    ) {
        self.demo = Some(self.new_demo(Some((title.to_owned(), value)), window, cx));
        self.set_demo_open(true, window, cx);
    }

    pub fn demo(&self) -> Option<&Entity<DemoScreen>> {
        self.demo.as_ref()
    }

    pub fn demo_open(&self) -> bool {
        self.demo_open
    }

    fn new_demo(
        &mut self,
        file: TreeFile,
        window: &mut Window,
        cx: &mut gpui::Context<Self>,
    ) -> Entity<DemoScreen> {
        let demo = cx.new(|cx| DemoScreen::new(file, cx));
        cx.subscribe_in(&demo, window, |this, _, _: &CloseDemo, window, cx| {
            this.set_demo_open(false, window, cx);
        })
        .detach();
        demo
    }

    fn show_demo(&mut self, id: DemoId, window: &mut Window, cx: &mut gpui::Context<Self>) {
        if self.demo.is_none() {
            self.demo = Some(self.new_demo(None, window, cx));
        }
        if let Some(demo) = &self.demo {
            demo.update(cx, |d, cx| d.show(id, cx));
        }
        self.set_demo_open(true, window, cx);
    }

    fn toggle_demo(&mut self, window: &mut Window, cx: &mut gpui::Context<Self>) {
        if self.demo.is_none() {
            self.demo = Some(self.new_demo(None, window, cx));
        }
        let open = !self.demo_open;
        self.set_demo_open(open, window, cx);
    }

    /// The only place focus moves for the demo screen: mode decides the owner.
    fn set_demo_open(&mut self, open: bool, window: &mut Window, cx: &mut gpui::Context<Self>) {
        self.demo_open = open && self.demo.is_some();
        let target = match (&self.demo, self.demo_open) {
            (Some(demo), true) => demo.focus_handle(cx),
            _ => self.composer.focus_handle(cx),
        };
        window.focus(&target, cx);
        cx.notify();
    }

    /// Build the regions around the shared `state`, sending composer input
    /// through `sink`, and focus the composer.
    pub fn new(
        state: Entity<AppState>,
        devforge: Entity<DevforgePanel>,
        sidebar: Entity<SidebarView>,
        sink: Box<dyn MessageSink>,
        window: &mut Window,
        cx: &mut gpui::Context<Self>,
    ) -> Self {
        let status_bar = cx.new(|_| StatusBar::new(state.clone()));
        let transcript = cx.new(|_| TranscriptView::new(state.clone()));
        let settings = cx.new(SettingsMenu::new);
        let composer = cx.new(|cx| Composer::new(state.clone(), sink, settings.clone(), cx));
        // Wire return focus after both entities exist.
        let composer_focus = composer.focus_handle(cx);
        settings.update(cx, |s, _| s.set_return_focus(composer_focus));
        let tasks_panel = cx.new(|_| TasksPanel::new());
        let view_picker = cx.new(|_| ViewPicker::new(state.clone()));
        let model_chooser = cx.new(|_| ModelChooserView::new(state.clone()));
        let session_tree = cx.new(|_| SessionTreeView::new(state.clone()));
        let synopsis = cx.new(|_| SynopsisView::new(state.clone()));
        let facet_indicator = cx.new(|_| FacetIndicator::new(state.clone()));
        window.focus(&composer.focus_handle(cx), cx);
        let demo_bar = cx.new(DemoBar::new);
        cx.subscribe_in(
            &demo_bar,
            window,
            |this, _, event: &BarEvent, window, cx| match event {
                BarEvent::Show(id) => this.show_demo(*id, window, cx),
                BarEvent::Hide => this.set_demo_open(false, window, cx),
                BarEvent::Leave => {
                    let open = this.demo_open;
                    this.set_demo_open(open, window, cx);
                }
            },
        )
        .detach();
        // gpui hides the mouse pointer on typing and does not always bring it back.
        cx.set_cursor_hide_mode(gpui::CursorHideMode::Never);
        Self {
            state,
            devforge,
            sidebar,
            status_bar,
            transcript,
            composer,
            settings,
            tasks_panel,
            view_picker,
            model_chooser,
            session_tree,
            synopsis,
            facet_indicator,
            demo: None,
            demo_open: false,
            demo_bar,
        }
    }
}
