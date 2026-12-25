//! Devforge sidebar panel (top-left column above the project tree):
//! profile buttons, service cards with live state dots and log tails.
//! Pure view over [`crate::devforge::DevforgeEvent`]s — all state comes
//! from the daemon snapshot; clicks go back as [`DevforgeCmd`]s.

use gpui::accesskit::Role;
use gpui::prelude::*;
use gpui::{div, px, rgb, ClickEvent, Context, Render, SharedString, Styled, Window};

use crate::devforge::{DevforgeCmd, DevforgeEvent, DevforgeHandle, ScenarioStatus};

/// Palette: dark surfaces consistent with the rest of the sidebar.
const BG: u32 = 0x10_10_14;
const CARD: u32 = 0x16_16_1b;
const TEXT: u32 = 0xd8_d8_df;
const TEXT_DIM: u32 = 0x9a_9a_a5;
const BUTTON_BG: u32 = 0x26_26_2e;
const BUTTON_HOVER: u32 = 0x32_32_3c;

/// State-dot color (spec: idle gray, compile amber, up green, fail red).
fn state_color(state: &str) -> u32 {
    match state {
        "up" => 0x3f_bf_6f,
        "compiling" | "starting" | "stopping" => 0xd9_a2_4a,
        "failed" => 0xb0_5a_5a,
        _ => TEXT_DIM,
    }
}

/// One service card's view model.
struct CardRow {
    name: SharedString,
    state: SharedString,
    dot: u32,
    lazy: bool,
    tail: SharedString,
}

/// The panel: a scenario snapshot plus a connection state.
pub struct DevforgePanel {
    connected: bool,
    scenario: SharedString,
    profiles: Vec<String>,
    jobs: Vec<devforge_core::client::JobInfo>,
    services: Vec<CardRow>,
    message: Option<SharedString>,
    handle: DevforgeHandle,
}

impl DevforgePanel {
    /// New (disconnected) panel holding a command handle.
    #[must_use]
    pub fn new(handle: DevforgeHandle) -> Self {
        Self {
            connected: false,
            scenario: "devforge".into(),
            profiles: Vec::new(),
            jobs: Vec::new(),
            services: Vec::new(),
            message: None,
            handle,
        }
    }

    /// Fold one bridge event into the view model.
    pub fn apply(&mut self, event: DevforgeEvent) {
        match event {
            DevforgeEvent::Connected(status) => self.apply_status(status),
            DevforgeEvent::Stream(devforge_core::ipc::StreamEvent::Transition(t)) => {
                if let Some(row) = self.services.iter_mut().find(|r| *r.name == t.service) {
                    row.state = crate::devforge::state_name(t.to).into();
                    row.dot = state_color(crate::devforge::state_name(t.to));
                }
            }
            DevforgeEvent::Stream(devforge_core::ipc::StreamEvent::LogLine {
                service,
                line,
                ..
            }) => {
                if let Some(row) = self.services.iter_mut().find(|r| *r.name == service) {
                    row.tail = tail_of(&line);
                }
            }
            DevforgeEvent::Stream(_) => {}
            DevforgeEvent::Gone(why) => {
                self.connected = false;
                self.message = Some(why.into());
            }
        }
    }

    fn apply_status(&mut self, status: ScenarioStatus) {
        self.connected = true;
        self.message = None;
        self.scenario = status.name.clone().into();
        self.profiles = status.profiles.clone();
        self.jobs = status.jobs.clone();
        self.services = status
            .services
            .iter()
            .map(|s| CardRow {
                name: s.name.clone().into(),
                state: crate::devforge::state_name(s.state).into(),
                dot: state_color(crate::devforge::state_name(s.state)),
                lazy: s.lazy,
                tail: SharedString::default(),
            })
            .collect();
    }

    fn button(
        &self,
        id: impl Into<SharedString>,
        label: impl Into<SharedString>,
        cmd: DevforgeCmd,
        cx: &mut Context<Self>,
    ) -> gpui::Stateful<gpui::Div> {
        let label = label.into();
        div()
            .id(id.into())
            .role(Role::Button)
            .aria_label(label.clone())
            .px_2()
            .py_1()
            .rounded_sm()
            .bg(rgb(BUTTON_BG))
            .text_xs()
            .text_color(rgb(TEXT))
            .cursor_pointer()
            .hover(|style| style.bg(rgb(BUTTON_HOVER)))
            .on_click(cx.listener(move |this, _: &ClickEvent, _, _cx| {
                this.handle.send(cmd.clone());
            }))
            .child(label)
    }
}

/// Last line of a log buffer, truncated for the card.
fn tail_of(line: &str) -> SharedString {
    let last = line.lines().next_back().unwrap_or_default();
    let mut shown: String = last.chars().take(60).collect();
    if last.chars().count() > 60 {
        shown.push('…');
    }
    shown.into()
}

impl Render for DevforgePanel {
    fn render(&mut self, _window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        div()
            .id("devforge-panel")
            .flex()
            .flex_col()
            .gap_2()
            .p_3()
            .bg(rgb(BG))
            .text_color(rgb(TEXT))
            .text_size(px(12.0))
            // header
            .child(
                div()
                    .flex()
                    .items_center()
                    .gap_2()
                    .child(
                        div()
                            .w(px(8.0))
                            .h(px(8.0))
                            .rounded_full()
                            .bg(rgb(if self.connected { 0x3f_bf_6f } else { TEXT_DIM })),
                    )
                    .child(
                        div()
                            .text_xs()
                            .text_color(rgb(TEXT_DIM))
                            .child(self.scenario.clone()),
                    ),
            )
            // profile buttons + stop
            .child(
                div()
                    .flex()
                    .flex_wrap()
                    .gap_2()
                    .children(self.profiles.iter().map(|p| {
                        self.button(
                            &format!("profile-{p}"),
                            p,
                            DevforgeCmd::StartProfile(Some(p.clone())),
                            cx,
                        )
                    }))
                    .when(self.connected, |row| {
                        row.child(self.button("stop-all", "stop", DevforgeCmd::StopAll, cx))
                            .child(self.button("reload", "reload", DevforgeCmd::Reload, cx))
                    }),
            )
            // job buttons
            .when(!self.jobs.is_empty(), |col| {
                col.child(
                    div()
                        .flex()
                        .flex_wrap()
                        .gap_2()
                        .children(self.jobs.iter().map(|j| {
                            self.button(
                                &format!("job-{}", j.name),
                                if j.stale {
                                    format!("{} (stale)", j.name)
                                } else {
                                    j.name.clone()
                                },
                                DevforgeCmd::RunJob(j.name.clone()),
                                cx,
                            )
                        })),
                )
            })
            // service cards
            .children(self.services.iter().map(|row| {
                let meta = if row.lazy { " lazy" } else { "" };
                div()
                    .id(SharedString::from(format!("service-{}", row.name)))
                    .role(Role::Group)
                    .aria_label(format!("service {}", row.name))
                    .aria_description(row.state.clone())
                    .flex()
                    .flex_col()
                    .gap(px(2.0))
                    .px_2()
                    .py_1()
                    .rounded_md()
                    .bg(rgb(CARD))
                    .child(
                        div()
                            .flex()
                            .items_center()
                            .gap_2()
                            .child(div().w(px(8.0)).h(px(8.0)).rounded_full().bg(rgb(row.dot)))
                            .child(div().child(row.name.clone()))
                            .child(
                                div()
                                    .text_xs()
                                    .text_color(rgb(TEXT_DIM))
                                    .child(format!("{}{meta}", row.state)),
                            ),
                    )
                    .when(!row.tail.is_empty(), |card| {
                        card.child(
                            div()
                                .text_xs()
                                .text_color(rgb(TEXT_DIM))
                                .child(row.tail.clone()),
                        )
                    })
            }))
            // connection / error line
            .when_some(self.message.clone(), |col, msg| {
                col.child(
                    div()
                        .id("devforge-message")
                        .role(Role::Status)
                        .aria_label(msg.clone())
                        .text_xs()
                        .text_color(rgb(TEXT_DIM))
                        .child(msg),
                )
            })
            .text_color(rgb(TEXT))
            .text_size(px(12.0))
    }
}
