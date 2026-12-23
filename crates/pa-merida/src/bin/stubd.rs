//! pa-merida-stubd: a scriptable stub daemon for deterministic Gherkin scenarios.
//!
//! Usage:
//!   pa-merida-stubd --script <file.json> --socket <path.sock> --log <events.jsonl>
//!
//! Protocol:
//!   - Binds to <socket>, accepts one client connection.
//!   - Sends daemon_hello.
//!   - Answers `list` with the sessions from the script.
//!   - Answers `get_rlm_children` with the script's get_rlm_children data.
//!   - Answers `get_available_models` with the script's `available_models`,
//!     `get_state` with its `state`, and `set_model` with success (updating
//!     the state's model) or the script's `set_model_error`.
//!   - Answers `prompt` commands using prompt_replies in order (cycles on last).
//!   - After `attach`, plays events whose trigger == "after_attach".
//!   - After each successful `prompt`, plays events whose trigger == "after_prompt".
//!   - Every received command and sent event is logged to <log> as JSONL.
//!
//! Script format (see fixtures/stubd/*.json):
//! {
//!   "sessions": [{"activeSessionId":"stub-sess-1", ...}],
//!   "get_rlm_children": {"children":[], "eventSequence":0},
//!   "prompt_replies": [{"success":true|false, "error":"..."}],
//!   "events": [
//!     {"trigger":"after_attach"|"after_prompt", "delay_ms":100,
//!      "frame":{"type":"session_event","activeSessionId":"stub-sess-1","event":{...}}}
//!   ]
//! }

use serde_json::{json, Value};
use tokio::io::{AsyncBufReadExt, AsyncWriteExt, BufReader};
use tokio::net::UnixListener;

const DAEMON_PROTOCOL_NAME: &str = "prime-agent.daemon";
const DAEMON_PROTOCOL_VERSION: u64 = 7;

#[derive(Debug, serde::Deserialize)]
struct Script {
    #[serde(default)]
    sessions: Vec<Value>,
    #[serde(default)]
    get_rlm_children: Value,
    #[serde(default)]
    prompt_replies: Vec<PromptReply>,
    /// Answer to `get_available_models`: the `models` array.
    #[serde(default)]
    available_models: Vec<Value>,
    /// Answer to `get_state` (`{model, thinkingLevel}`); a successful
    /// `set_model` rewrites its `model` to the requested one.
    #[serde(default)]
    state: Value,
    /// When set, `set_model` is refused with this message.
    #[serde(default)]
    set_model_error: Option<String>,
    #[serde(default)]
    events: Vec<ScriptEvent>,
}

#[derive(Debug, serde::Deserialize, Clone)]
struct PromptReply {
    success: bool,
    #[serde(default)]
    error: Option<String>,
}

#[derive(Debug, serde::Deserialize, Clone)]
struct ScriptEvent {
    trigger: String,
    #[serde(default)]
    delay_ms: u64,
    frame: Value,
}

struct Logger {
    file: tokio::fs::File,
}

impl Logger {
    async fn new(path: &std::path::Path) -> std::io::Result<Self> {
        let file = tokio::fs::OpenOptions::new()
            .create(true)
            .truncate(true)
            .write(true)
            .open(path)
            .await?;
        Ok(Self { file })
    }

    async fn write(&mut self, record: Value) {
        let mut line = serde_json::to_string(&record).unwrap_or_default();
        line.push('\n');
        let _ = self.file.write_all(line.as_bytes()).await;
        let _ = self.file.flush().await;
    }
}

#[tokio::main]
async fn main() -> anyhow::Result<()> {
    let args: Vec<String> = std::env::args().collect();
    let get_arg = |flag: &str| -> Option<std::path::PathBuf> {
        args.windows(2)
            .find(|w| w[0] == flag)
            .map(|w| std::path::PathBuf::from(&w[1]))
    };

    let script_path = get_arg("--script")
        .ok_or_else(|| anyhow::anyhow!("--script <file> is required"))?;
    let socket_path = get_arg("--socket")
        .ok_or_else(|| anyhow::anyhow!("--socket <path> is required"))?;
    let log_path = get_arg("--log")
        .ok_or_else(|| anyhow::anyhow!("--log <path> is required"))?;

    let script_text = std::fs::read_to_string(&script_path)
        .map_err(|e| anyhow::anyhow!("Cannot read script {:?}: {e}", script_path))?;
    let script: Script = serde_json::from_str(&script_text)
        .map_err(|e| anyhow::anyhow!("Cannot parse script {:?}: {e}", script_path))?;

    // Remove stale socket.
    let _ = std::fs::remove_file(&socket_path);

    let listener = UnixListener::bind(&socket_path)
        .map_err(|e| anyhow::anyhow!("bind {:?}: {e}", socket_path))?;

    eprintln!("pa-merida-stubd: listening on {:?}", socket_path);
    // Print "ready\n" to stdout so the runner knows it is up.
    println!("ready");

    let (stream, _) = listener.accept().await?;
    eprintln!("pa-merida-stubd: client connected");

    let (reader_half, mut writer) = stream.into_split();
    let mut reader = BufReader::new(reader_half);
    let mut logger = Logger::new(&log_path).await?;

    // Send daemon_hello.
    let hello = json!({
        "type": "daemon_hello",
        "protocol": { "name": DAEMON_PROTOCOL_NAME, "version": DAEMON_PROTOCOL_VERSION }
    });
    send_frame(&mut writer, &hello).await?;
    logger.write(json!({"direction":"sent","frame":hello})).await;

    let attach_events: Vec<ScriptEvent> = script
        .events
        .iter()
        .filter(|e| e.trigger == "after_attach")
        .cloned()
        .collect();
    let prompt_events: Vec<ScriptEvent> = script
        .events
        .iter()
        .filter(|e| e.trigger == "after_prompt")
        .cloned()
        .collect();

    let list_data = json!({ "sessions": script.sessions });
    let mut state = script.state.clone();
    let mut prompt_reply_idx: usize = 0;
    let fallback_reply = PromptReply { success: true, error: None };
    let prompt_replies = &script.prompt_replies;

    let mut line = String::new();

    loop {
        line.clear();
        match reader.read_line(&mut line).await {
            Ok(0) | Err(_) => {
                eprintln!("pa-merida-stubd: client disconnected");
                break;
            }
            Ok(_) => {}
        }
        let trimmed = line.trim();
        if trimmed.is_empty() {
            continue;
        }
        let envelope: Value = match serde_json::from_str(trimmed) {
            Ok(v) => v,
            Err(e) => {
                eprintln!("pa-merida-stubd: bad JSON: {e}");
                continue;
            }
        };

        logger.write(json!({"direction":"received","frame":envelope})).await;

        let id = envelope.get("id").cloned().unwrap_or(Value::Null);
        let command_type = envelope
            .pointer("/command/type")
            .and_then(Value::as_str)
            .unwrap_or_default()
            .to_owned();

        let reply = match command_type.as_str() {
            "list" => json!({
                "type": "response",
                "id": id,
                "command": "list",
                "success": true,
                "data": list_data
            }),
            "attach" => json!({
                "type": "response",
                "id": id,
                "command": "attach",
                "success": true,
                "data": {}
            }),
            "get_rlm_children" => json!({
                "type": "response",
                "id": id,
                "command": "get_rlm_children",
                "success": true,
                "data": script.get_rlm_children
            }),
            "get_available_models" => json!({
                "type": "response",
                "id": id,
                "command": "get_available_models",
                "success": true,
                "data": { "models": script.available_models }
            }),
            "get_state" => json!({
                "type": "response",
                "id": id,
                "command": "get_state",
                "success": true,
                "data": state
            }),
            "set_model" => match &script.set_model_error {
                Some(error) => json!({
                    "type": "response",
                    "id": id,
                    "command": "set_model",
                    "success": false,
                    "error": error
                }),
                None => {
                    state["model"] = json!({
                        "provider": envelope.pointer("/command/provider"),
                        "id": envelope.pointer("/command/modelId"),
                    });
                    json!({
                        "type": "response",
                        "id": id,
                        "command": "set_model",
                        "success": true,
                        "data": state["model"]
                    })
                }
            },
            "prompt" => {
                let reply_def = if prompt_replies.is_empty() {
                    &fallback_reply
                } else {
                    let idx = prompt_reply_idx.min(prompt_replies.len() - 1);
                    &prompt_replies[idx]
                };
                let was_success = reply_def.success;
                let r = json!({
                    "type": "response",
                    "id": id,
                    "command": "prompt",
                    "success": reply_def.success,
                    "error": reply_def.error
                });
                // Advance reply index.
                if prompt_reply_idx < prompt_replies.len().saturating_sub(1) {
                    prompt_reply_idx += 1;
                }
                // Send reply, then play prompt events if accepted.
                send_frame(&mut writer, &r).await?;
                logger.write(json!({"direction":"sent","frame":r})).await;
                if was_success && !prompt_events.is_empty() {
                    play_events(&mut writer, &mut logger, &prompt_events).await;
                }
                // Skip generic send below.
                continue;
            }
            _ => json!({
                "type": "response",
                "id": id,
                "command": command_type,
                "success": true,
                "data": {}
            }),
        };

        send_frame(&mut writer, &reply).await?;
        logger.write(json!({"direction":"sent","frame":reply})).await;

        // After attach: play attach-triggered events.
        if command_type == "attach" && !attach_events.is_empty() {
            play_events(&mut writer, &mut logger, &attach_events).await;
        }
    }

    eprintln!("pa-merida-stubd: done");
    Ok(())
}

async fn send_frame(
    writer: &mut tokio::net::unix::OwnedWriteHalf,
    frame: &Value,
) -> anyhow::Result<()> {
    let mut line = serde_json::to_string(frame).unwrap_or_default();
    line.push('\n');
    writer.write_all(line.as_bytes()).await?;
    Ok(())
}

async fn play_events(
    writer: &mut tokio::net::unix::OwnedWriteHalf,
    logger: &mut Logger,
    events: &[ScriptEvent],
) {
    for ev in events {
        if ev.delay_ms > 0 {
            tokio::time::sleep(std::time::Duration::from_millis(ev.delay_ms)).await;
        }
        if let Err(e) = send_frame(writer, &ev.frame).await {
            eprintln!("pa-merida-stubd: write event failed: {e}");
            return;
        }
        logger
            .write(json!({"direction":"sent","frame":ev.frame}))
            .await;
    }
}
