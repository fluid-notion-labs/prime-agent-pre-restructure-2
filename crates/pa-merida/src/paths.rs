//! Runtime path resolution for pa-merida.
//!
//! All durable state lives under `<agent_dir>/merida/`; nothing is derived
//! from `CARGO_MANIFEST_DIR`.

use std::path::{Path, PathBuf};

use anyhow::{Context, Result};

/// The merida state directory: `<agent_dir>/merida/`.
///
/// Resolves via [`pa_types::platform::dirs::agent_dir`], which honours
/// `PRIME_AGENT_CODING_AGENT_DIR`.
///
/// # Errors
///
/// Returns an error when the agent directory cannot be resolved (no `HOME`
/// and no `PRIME_AGENT_CODING_AGENT_DIR`).
pub fn merida_state_dir() -> Result<PathBuf> {
    let base = pa_types::platform::dirs::agent_dir().context(
        "cannot determine agent state directory; set HOME or PRIME_AGENT_CODING_AGENT_DIR",
    )?;
    Ok(base.join("merida"))
}

/// The sidebar database path within `state_dir`.
#[must_use]
pub fn sidebar_db_path(state_dir: &Path) -> PathBuf {
    state_dir.join("sidebar.db")
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::Mutex;

    static ENV_LOCK: Mutex<()> = Mutex::new(());

    fn with_env(vars: &[(&str, Option<&str>)], body: impl FnOnce()) {
        let _guard = ENV_LOCK
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner);
        let prev: Vec<_> = vars
            .iter()
            .map(|(k, _)| (*k, std::env::var_os(k)))
            .collect();
        for (k, v) in vars {
            match v {
                Some(val) => std::env::set_var(k, val),
                None => std::env::remove_var(k),
            }
        }
        body();
        for (k, v) in prev {
            match v {
                Some(val) => std::env::set_var(k, val),
                None => std::env::remove_var(k),
            }
        }
    }

    #[test]
    #[cfg(unix)]
    fn state_dir_uses_prime_agent_coding_agent_dir_override() {
        with_env(
            &[("PRIME_AGENT_CODING_AGENT_DIR", Some("/tmp/test-agent"))],
            || {
                let dir = merida_state_dir().unwrap();
                assert_eq!(dir, PathBuf::from("/tmp/test-agent/merida"));
            },
        );
    }

    #[test]
    #[cfg(unix)]
    fn state_dir_falls_back_to_home_dot_prime_agent() {
        with_env(
            &[
                ("HOME", Some("/home/testuser")),
                ("PRIME_AGENT_CODING_AGENT_DIR", None),
            ],
            || {
                let dir = merida_state_dir().unwrap();
                assert_eq!(
                    dir,
                    PathBuf::from("/home/testuser/.prime/agent/merida")
                );
            },
        );
    }

    #[test]
    #[cfg(unix)]
    fn state_dir_errors_when_home_unresolvable() {
        with_env(
            &[
                ("HOME", None),
                ("PRIME_AGENT_CODING_AGENT_DIR", None),
            ],
            || {
                assert!(
                    merida_state_dir().is_err(),
                    "expected error when HOME unresolvable"
                );
            },
        );
    }
    // --- daemon socket resolution ---

    #[test]
    #[cfg(unix)]
    fn daemon_socket_env_overrides_default() {
        // Regression: pa-merida used default_daemon_socket_path() directly and
        // ignored PRIME_AGENT_DAEMON_SOCKET, so targeting a second daemon was
        // impossible without recompiling.
        with_env(
            &[("PRIME_AGENT_DAEMON_SOCKET", Some("/tmp/test-daemon.sock"))],
            || {
                let path = pa_daemon::socket::resolve_daemon_socket_path(None);
                assert_eq!(path, PathBuf::from("/tmp/test-daemon.sock"));
            },
        );
    }

    #[test]
    #[cfg(unix)]
    fn daemon_socket_flag_wins_over_env() {
        with_env(
            &[("PRIME_AGENT_DAEMON_SOCKET", Some("/tmp/env-daemon.sock"))],
            || {
                let path = pa_daemon::socket::resolve_daemon_socket_path(
                    Some("/tmp/flag-daemon.sock"),
                );
                assert_eq!(path, PathBuf::from("/tmp/flag-daemon.sock"));
            },
        );
    }

    #[test]
    #[cfg(unix)]
    fn daemon_socket_falls_back_to_default_when_env_unset() {
        with_env(&[("PRIME_AGENT_DAEMON_SOCKET", None)], || {
            let path = pa_daemon::socket::resolve_daemon_socket_path(None);
            let default = pa_daemon::socket::default_daemon_socket_path();
            assert_eq!(path, default);
        });
    }

}
