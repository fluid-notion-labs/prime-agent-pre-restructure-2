//! Debug-only bridge from pa-merida to dev-relay.
//!
//! Active only in debug builds when `PA_RELAY_URL` (for example
//! `http://127.0.0.1:8642`) is set. Posts the window's accessibility tree to
//! `/data/a11y` and long-polls `/control` for semantic a11y actions.

use std::io::{Read, Write};
use std::net::TcpStream;
use std::sync::mpsc::{self, Receiver, Sender};
use std::time::{Duration, SystemTime, UNIX_EPOCH};

use gpui::{accesskit, AnyWindowHandle, App, AppContext, Render, WindowHandle};
use serde_json::{json, Value};

const BIN: &str = "pa-merida";
const CONTROL_READ_TIMEOUT: Duration = Duration::from_secs(10);

/// What an agent asked the window to do to one node.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum RelayActionKind {
    Click,
    Focus,
    Blur,
}

/// One semantic action from dev-relay's `a11y_act` tool; `node_id` is the accesskit id.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct RelayAction {
    pub node_id: u64,
    pub kind: RelayActionKind,
}

/// Handle to the relay threads: feed trees in, take actions out.
pub struct DevRelay {
    tree_tx: Sender<String>,
    actions_rx: Receiver<RelayAction>,
}

impl DevRelay {
    /// Reads `PA_RELAY_URL`; returns `None` when unset.
    #[must_use]
    pub fn from_env() -> Option<Self> {
        let url = std::env::var("PA_RELAY_URL").ok()?;
        let addr = url
            .trim_start_matches("http://")
            .trim_end_matches('/')
            .to_string();
        let millis = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .map_or(0, |d| d.as_millis());
        let session = format!("m{:x}{:x}", std::process::id(), millis % 0xfff_ffff);
        let (tree_tx, tree_rx) = mpsc::channel::<String>();
        let (actions_tx, actions_rx) = mpsc::channel();

        let post_addr = addr.clone();
        let post_session = session.clone();
        std::thread::spawn(move || {
            let mut last: Option<Value> = None;
            while let Ok(text) = tree_rx.recv() {
                let Ok(mut tree) = serde_json::from_str::<Value>(&text) else {
                    continue;
                };
                // The per-frame counters change every frame; compare without them.
                if let Some(map) = tree.as_object_mut() {
                    map.remove("frame");
                }
                if last.as_ref() == Some(&tree) {
                    continue;
                }
                let body = json!({"t": now_ms(), "tree": tree}).to_string();
                let path = format!("/data/a11y?bin={BIN}&session={post_session}");
                if let Err(err) = http(
                    &post_addr,
                    "POST",
                    &path,
                    body.as_bytes(),
                    Duration::from_secs(5),
                ) {
                    tracing::warn!("dev-relay a11y post failed: {err}");
                    continue;
                }
                last = Some(tree);
            }
        });

        std::thread::spawn(move || {
            let path = format!("/control?bin={BIN}&session={session}");
            loop {
                match http(&addr, "GET", &path, b"", CONTROL_READ_TIMEOUT) {
                    Ok(body) => {
                        let commands: Vec<Value> = serde_json::from_str(&body).unwrap_or_default();
                        for action in commands.iter().filter_map(parse_action) {
                            if actions_tx.send(action).is_err() {
                                return;
                            }
                        }
                    }
                    Err(err) => {
                        tracing::warn!("dev-relay control poll failed: {err}");
                        std::thread::sleep(Duration::from_secs(2));
                    }
                }
            }
        });

        Some(Self {
            tree_tx,
            actions_rx,
        })
    }

    pub fn send_tree(&self, tree_json: String) {
        let _ = self.tree_tx.send(tree_json);
    }

    #[must_use]
    pub fn take_actions(&self) -> Vec<RelayAction> {
        self.actions_rx.try_iter().collect()
    }
}

/// Starts the relay (if `PA_RELAY_URL` is set) and a 500 ms task that forces
/// a11y on, ships the tree, and drains incoming actions.
pub fn spawn_pump<V: Render + 'static>(cx: &mut App, window_handle: WindowHandle<V>) {
    let Some(relay) = DevRelay::from_env() else {
        return;
    };
    cx.spawn(async move |cx| loop {
        cx.background_executor()
            .timer(Duration::from_millis(500))
            .await;
        let updated = window_handle.update(cx, |_, window, _| {
            window.force_a11y_active();
            let tree = window.debug_a11y_tree_json();
            if tree.is_none() {
                // An idle window draws no frame, so force one to build the tree.
                window.refresh();
            }
            tree
        });
        match updated {
            Ok(Some(tree)) => relay.send_tree(tree),
            Ok(None) => {}
            Err(_) => break,
        }
        let pending = relay.take_actions();
        if !pending.is_empty() {
            let _ = dispatch_actions(window_handle, &pending, cx);
        }
    })
    .detach();
}

/// Dispatches `actions` into the window, as the pump does for relay commands.
///
/// Goes through the untyped handle: `WindowHandle::update` leases the root view
/// for the whole closure, and an action that redraws the window (a mode change,
/// for example) re-renders the root and panics on the double lease.
///
/// # Errors
/// Returns an error when the window has been closed.
pub fn dispatch_actions<V: Render + 'static>(
    window_handle: WindowHandle<V>,
    actions: &[RelayAction],
    cx: &mut impl AppContext,
) -> anyhow::Result<()> {
    AnyWindowHandle::from(window_handle).update(cx, |_, window, cx| {
        for action in actions {
            window.dispatch_a11y_action(relay_action_to_request(action), cx);
        }
        tracing::info!(
            "dev-relay dispatched {} a11y action(s): {actions:?}",
            actions.len()
        );
    })
}

/// Converts a [`RelayAction`] received from the dev-relay control channel
/// into an accesskit [`ActionRequest`] suitable for [`gpui::Window::dispatch_a11y_action`].
#[must_use]
pub fn relay_action_to_request(action: &RelayAction) -> accesskit::ActionRequest {
    let ak_action = match action.kind {
        RelayActionKind::Click => accesskit::Action::Click,
        RelayActionKind::Focus => accesskit::Action::Focus,
        RelayActionKind::Blur => accesskit::Action::Blur,
    };
    accesskit::ActionRequest {
        action: ak_action,
        target_tree: accesskit::TreeId::ROOT,
        target_node: accesskit::NodeId(action.node_id),
        data: None,
    }
}

fn parse_action(command: &Value) -> Option<RelayAction> {
    if command.get("op")?.as_str()? != "a11y_action" {
        return None;
    }
    let node_id = command.get("node_id")?.as_str()?.parse().ok()?;
    let kind = match command.get("action")?.as_str()? {
        "click" => RelayActionKind::Click,
        "focus" => RelayActionKind::Focus,
        "blur" => RelayActionKind::Blur,
        _ => return None,
    };
    Some(RelayAction { node_id, kind })
}

fn now_ms() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_or(0, |d| u64::try_from(d.as_millis()).unwrap_or(u64::MAX))
}

fn http(
    addr: &str,
    method: &str,
    path: &str,
    body: &[u8],
    timeout: Duration,
) -> std::io::Result<String> {
    let mut stream = TcpStream::connect(addr)?;
    stream.set_read_timeout(Some(timeout))?;
    stream.set_write_timeout(Some(timeout))?;
    let head = format!(
        "{method} {path} HTTP/1.1\r\nHost: {addr}\r\nConnection: close\r\nContent-Type: application/json\r\nContent-Length: {}\r\n\r\n",
        body.len()
    );
    stream.write_all(head.as_bytes())?;
    stream.write_all(body)?;
    let mut raw = Vec::new();
    stream.read_to_end(&mut raw)?;
    let text = String::from_utf8_lossy(&raw);
    let (head, rest) = text.split_once("\r\n\r\n").unwrap_or((&text, ""));
    let status_ok = head
        .split_whitespace()
        .nth(1)
        .is_some_and(|s| s.starts_with('2'));
    if status_ok {
        Ok(rest.to_string())
    } else {
        Err(std::io::Error::other(format!(
            "relay replied: {}",
            head.lines().next().unwrap_or("")
        )))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_a11y_action_commands() {
        let command = json!({"op": "a11y_action", "node_id": "42", "action": "click", "id": "c1"});
        assert_eq!(
            parse_action(&command),
            Some(RelayAction {
                node_id: 42,
                kind: RelayActionKind::Click
            })
        );
    }
}
