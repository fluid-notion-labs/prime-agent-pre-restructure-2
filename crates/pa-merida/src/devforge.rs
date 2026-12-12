//! Devforge bridge: pa-merida as an IPC client of the devforge daemon —
//! exactly the TUI's contract (`devforge_core::ipc::{Verb, StreamEvent}`),
//! no engine internals. The bridge owns one control connection plus one
//! subscription connection on the app's tokio runtime and offers two
//! outbound channels: [`DevforgeEvent`]s for the sidebar panel, and
//! notice strings for the agent seam (wiring.rs forwards them into the
//! daemon session as `[devforge]` prompts, and parses the agent's
//! `devforge …` reply lines back into [`DevforgeCmd`]s — the agent sees
//! devforge in-session and can steer it).

use std::path::{Path, PathBuf};

use devforge_core::client::Client;
use devforge_core::ipc::{Reply, StreamEvent, Verb};
use devforge_core::state::{ServiceState, Transition};
use tokio::sync::mpsc::{self, UnboundedReceiver, UnboundedSender};

/// Re-exported for the panel: one card's worth of daemon status.
pub use devforge_core::client::ScenarioStatus;

/// Seconds of connect polling after spawning a detached daemon.
const CONNECT_POLLS: usize = 50;
const CONNECT_POLL_MS: u64 = 200;

/// A command for the devforge daemon: sent by panel clicks, or parsed
/// out of the agent's reply text by [`parse_directive`].
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub enum DevforgeCmd {
    /// Start a profile (`None` = the default, non-lazy set).
    StartProfile(Option<String>),
    StartService(String),
    Restart(String),
    StopService(String),
    StopAll,
    RunJob(String),
    Logs(String),
    Status,
    Reload,
}

impl DevforgeCmd {
    /// The wire verb for this command.
    fn verb(&self) -> Verb {
        match self.clone() {
            DevforgeCmd::StartProfile(profile) => Verb::ScenarioStart { profile },
            DevforgeCmd::StartService(name) => Verb::ServiceStart {
                name,
                wait_for_ready: None,
            },
            DevforgeCmd::Restart(name) => Verb::ServiceRestart { name },
            DevforgeCmd::StopService(name) => Verb::ServiceStop { name },
            DevforgeCmd::StopAll => Verb::ScenarioStop,
            DevforgeCmd::RunJob(name) => Verb::JobRun { name },
            DevforgeCmd::Logs(name) => Verb::ServiceLogs {
                name,
                tail: Some(5),
                before: None,
            },
            DevforgeCmd::Status => Verb::ScenarioStatus,
            DevforgeCmd::Reload => Verb::ScenarioReload,
        }
    }
}

/// Events for the sidebar panel.
#[derive(Debug)]
pub enum DevforgeEvent {
    /// The daemon answered a status call (snapshot).
    Connected(ScenarioStatus),
    /// One live stream event (transition / log line / build signal).
    Stream(StreamEvent),
    /// The daemon is gone or never came up; carries the reason.
    Gone(String),
}

/// Handle for sending [`DevforgeCmd`]s (panel clicks, agent directives).
#[derive(Clone)]
pub struct DevforgeHandle {
    cmd_tx: UnboundedSender<DevforgeCmd>,
}

impl DevforgeHandle {
    /// Queue one command for the bridge task.
    pub fn send(&self, cmd: DevforgeCmd) {
        let _ = self.cmd_tx.send(cmd);
    }
}

/// The agent-side seam: commands out, notice strings in.
pub struct DevforgeSeam {
    /// Sends commands (parsed from agent replies by the wiring).
    pub handle: DevforgeHandle,
    /// Notices the wiring forwards into the daemon session as prompts.
    pub notices: UnboundedReceiver<String>,
}

/// Launch the bridge on `runtime`. `root` is the scenario repo root — the
/// daemon is spawned there on first connect if none is running.
pub fn launch(
    runtime: &tokio::runtime::Handle,
    root: PathBuf,
) -> (
    DevforgeHandle,
    UnboundedReceiver<DevforgeEvent>,
    DevforgeSeam,
) {
    let (cmd_tx, cmd_rx) = mpsc::unbounded_channel();
    let (events_tx, events_rx) = mpsc::unbounded_channel();
    let (notices_tx, notices_rx) = mpsc::unbounded_channel();
    runtime.spawn(run(root, cmd_rx, events_tx, notices_tx));
    let handle = DevforgeHandle { cmd_tx };
    (
        handle.clone(),
        events_rx,
        DevforgeSeam {
            handle,
            notices: notices_rx,
        },
    )
}

/// The bridge lifetime: connect (spawning the daemon if needed), snapshot,
/// then pump stream events to the panel and commands to the daemon until
/// the app goes away.
async fn run(
    root: PathBuf,
    mut cmd_rx: UnboundedReceiver<DevforgeCmd>,
    events_tx: UnboundedSender<DevforgeEvent>,
    notices_tx: UnboundedSender<String>,
) {
    let socket = root.join(devforge_core::ipc::DEFAULT_SOCKET_PATH);
    let Some(mut client) = connect(&socket, &root).await else {
        let _ = events_tx.send(DevforgeEvent::Gone(format!(
            "no daemon on {} — start one with `devforge serve` in {}",
            socket.display(),
            root.display()
        )));
        return;
    };

    // Stream events arrive on their own connection (same shape as the TUI).
    let (stream_tx, mut stream_rx) = mpsc::unbounded_channel::<StreamEvent>();
    let sub_socket = socket.clone();
    tokio::spawn(async move {
        let _ = Client::subscribe(sub_socket, stream_tx).await;
    });

    if let Ok(status) = client.status().await {
        let _ = notices_tx.send(greeting(&status));
        let _ = events_tx.send(DevforgeEvent::Connected(status));
    }

    loop {
        tokio::select! {
            event = stream_rx.recv() => match event {
                None => {
                    let _ = events_tx.send(DevforgeEvent::Gone("daemon stream closed".into()));
                    return;
                }
                Some(event) => {
                    if let StreamEvent::Transition(t) = &event {
                        let _ = notices_tx.send(transition_notice(t));
                    }
                    let _ = events_tx.send(DevforgeEvent::Stream(event));
                }
            },
            cmd = cmd_rx.recv() => match cmd {
                None => return,
                Some(cmd) => {
                    let reply = client.call(&cmd.verb()).await;
                    if let Some(notice) = reply_notice(&cmd, reply) {
                        let _ = notices_tx.send(notice);
                    }
                    // Resync after state-changing verbs.
                    if !matches!(cmd, DevforgeCmd::Status | DevforgeCmd::Logs(_)) {
                        let _ = client.status().await.map(|s| {
                            let _ = events_tx.send(DevforgeEvent::Connected(s.clone()));
                        });
                    }
                }
            },
        }
    }
}

/// Connect, spawning a detached daemon (root-anchored) when none answers.
async fn connect(socket: &Path, root: &Path) -> Option<Client> {
    if let Ok(client) = Client::connect(socket).await {
        return Some(client);
    }
    // Same handshake as the TUI/CLI: spawn, then poll by connecting — a
    // stale socket file exists but refuses connections.
    if devforge_core::ipc::spawn_detached_daemon(root).is_err() {
        return None;
    }
    for _ in 0..CONNECT_POLLS {
        if let Ok(client) = Client::connect(socket).await {
            return Some(client);
        }
        tokio::time::sleep(std::time::Duration::from_millis(CONNECT_POLL_MS)).await;
    }
    None
}

/// First-connect notice: what the daemon serves and how to steer it.
fn greeting(status: &ScenarioStatus) -> String {
    let services: Vec<String> = status.services.iter().map(|s| s.name.clone()).collect();
    format!(
        "devforge panel connected (scenario {}, services: {}). Steer it by replying with a line like `devforge start <profile>`, `devforge stop <service>`, `devforge status`, `devforge logs <service>`.",
        status.name,
        services.join(", ")
    )
}

/// Notice for one state transition: the vocabulary the agent reasons over.
fn transition_notice(t: &Transition) -> String {
    format!(
        "{}: {} -> {}",
        t.service,
        state_name(t.from),
        state_name(t.to)
    )
}

/// Wire name of a state ("up", "compiling", …). The shared vocabulary of
/// notices, panel cards, and the JSON wire.
pub fn state_name(state: ServiceState) -> &'static str {
    match state {
        ServiceState::Idle => "idle",
        ServiceState::Starting => "starting",
        ServiceState::Compiling => "compiling",
        ServiceState::Up => "up",
        ServiceState::Failed => "failed",
        ServiceState::Stopping => "stopping",
    }
}

/// Turn a command's reply into a notice (agent-facing result summary).
fn reply_notice(cmd: &DevforgeCmd, reply: Reply) -> Option<String> {
    match reply {
        Reply::Err { message } => Some(format!("devforge error: {message}")),
        Reply::Ok(value) => match cmd {
            DevforgeCmd::Status => Some(status_notice(&value)),
            DevforgeCmd::Logs(service) => Some(logs_notice(service, &value)),
            _ => None,
        },
    }
}

/// Human summary of a scenario_status payload.
fn status_notice(value: &serde_json::Value) -> String {
    let services: Vec<String> = value
        .get("services")
        .and_then(serde_json::Value::as_array)
        .map(|rows| {
            rows.iter()
                .filter_map(|s| {
                    let name = s.get("name")?.as_str()?;
                    let state = s.get("state")?.as_str()?;
                    Some(format!("{name}: {state}"))
                })
                .collect()
        })
        .unwrap_or_default();
    format!("status — {}", services.join(", "))
}

/// Tail of a service_logs payload.
fn logs_notice(service: &str, value: &serde_json::Value) -> String {
    let lines: Vec<String> = value
        .get("lines")
        .and_then(serde_json::Value::as_array)
        .map(|rows| {
            rows.iter()
                .filter_map(|l| l.get("line")?.as_str().map(str::to_owned))
                .collect()
        })
        .unwrap_or_default();
    format!("{service} tail:\n{}", lines.join("\n"))
}

/// A seam with no live bridge: commands go nowhere, notices can be pushed
/// and observed. For tests of the wiring side.
pub fn dead_seam() -> (
    DevforgeSeam,
    UnboundedSender<String>,
    UnboundedReceiver<DevforgeCmd>,
) {
    let (cmd_tx, cmd_rx) = mpsc::unbounded_channel();
    let (notices_tx, notices_rx) = mpsc::unbounded_channel();
    (
        DevforgeSeam {
            handle: DevforgeHandle { cmd_tx },
            notices: notices_rx,
        },
        notices_tx,
        cmd_rx,
    )
}

/// Parse the first `devforge …` line out of agent reply text.
///
/// Grammar (case-sensitive prefix, one directive per line):
/// `devforge start [profile:NAME|NAME]`, `devforge stop [SERVICE]`,
/// `devforge restart SERVICE`, `devforge job NAME`, `devforge logs SERVICE`,
/// `devforge status`, `devforge reload`.
/// Markdown decoration (bullets, quotes, backticks) is tolerated before the
/// word `devforge` so fenced replies still steer.
pub fn parse_directive(text: &str) -> Option<DevforgeCmd> {
    for line in text.lines() {
        let trimmed = line
            .trim_start_matches(['-', '>', '*', '`', ' '])
            .trim_start();
        let Some(rest) = trimmed.strip_prefix("devforge ") else {
            continue;
        };
        let mut words = rest.split_whitespace().map(|w| w.trim_matches('`'));
        let cmd = match words.next()? {
            "start" => match words.next() {
                None => DevforgeCmd::StartProfile(None),
                Some(arg) => {
                    if let Some(profile) = arg.strip_prefix("profile:") {
                        DevforgeCmd::StartProfile(Some(profile.to_owned()))
                    } else {
                        DevforgeCmd::StartService(arg.to_owned())
                    }
                }
            },
            "stop" => match words.next() {
                None => DevforgeCmd::StopAll,
                Some(arg) => DevforgeCmd::StopService(arg.to_owned()),
            },
            "restart" => DevforgeCmd::Restart(words.next()?.to_owned()),
            "job" => DevforgeCmd::RunJob(words.next()?.to_owned()),
            "logs" => DevforgeCmd::Logs(words.next()?.to_owned()),
            "status" => DevforgeCmd::Status,
            "reload" => DevforgeCmd::Reload,
            _ => return None,
        };
        return Some(cmd);
    }
    None
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn directive_grammar() {
        assert_eq!(
            parse_directive("devforge start build"),
            Some(DevforgeCmd::StartService("build".into()))
        );
        assert_eq!(
            parse_directive("devforge start profile:run"),
            Some(DevforgeCmd::StartProfile(Some("run".into())))
        );
        assert_eq!(
            parse_directive("devforge start"),
            Some(DevforgeCmd::StartProfile(None))
        );
        assert_eq!(parse_directive("devforge stop"), Some(DevforgeCmd::StopAll));
        assert_eq!(
            parse_directive("devforge stop merida"),
            Some(DevforgeCmd::StopService("merida".into()))
        );
        assert_eq!(
            parse_directive("devforge restart merida"),
            Some(DevforgeCmd::Restart("merida".into()))
        );
        assert_eq!(
            parse_directive("devforge job check"),
            Some(DevforgeCmd::RunJob("check".into()))
        );
        assert_eq!(
            parse_directive("devforge logs build"),
            Some(DevforgeCmd::Logs("build".into()))
        );
        assert_eq!(
            parse_directive("devforge status"),
            Some(DevforgeCmd::Status)
        );
        assert_eq!(
            parse_directive("devforge reload"),
            Some(DevforgeCmd::Reload)
        );
    }

    #[test]
    fn directive_finds_one_line_in_prose_and_tolerates_markdown() {
        let prose = "The build looks good.\n> devforge start profile:build\nDone.";
        assert_eq!(
            parse_directive(prose),
            Some(DevforgeCmd::StartProfile(Some("build".into())))
        );
        assert_eq!(
            parse_directive("- `devforge status`"),
            Some(DevforgeCmd::Status)
        );
    }

    #[test]
    fn non_directives_parse_to_none() {
        assert_eq!(parse_directive("hello there"), None);
        assert_eq!(parse_directive("devforge"), None);
        assert_eq!(parse_directive("devforge frobnicate x"), None);
        assert_eq!(parse_directive("the devforge start build"), None);
    }

    #[test]
    fn transition_notice_uses_wire_names() {
        let t: Transition = serde_json::from_value(serde_json::json!({
            "service": "merida",
            "from": "starting",
            "to": "up",
            "cause": "provider_pattern",
            "pattern": "pa-merida ready",
            "at_unix_ms": 1
        }))
        .unwrap();
        assert_eq!(transition_notice(&t), "merida: starting -> up");
    }

    #[test]
    fn status_notice_lists_services() {
        let v = serde_json::json!({ "services": [
            { "name": "build", "state": "idle" },
            { "name": "merida", "state": "up" }
        ]});
        assert_eq!(status_notice(&v), "status — build: idle, merida: up");
    }
}
