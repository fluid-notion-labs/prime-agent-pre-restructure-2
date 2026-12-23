//! Keymap: a table of bound keys with tier annotations.
//!
//! **Inner-circle** keys are the few important mode switches (ctrl-t,
//! ctrl-p, …). They are listened for from the first frame; presses during
//! loading go into a one-slot queue and are replayed when the UI is ready.
//!
//! **Other** keys are every other binding. They are active only after the
//! UI is ready and are dropped during loading.

/// The tier a binding belongs to.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum KeyTier {
    /// Mode-switch key: live from first frame, queued during loading.
    InnerCircle,
    /// All other bindings: active only when the UI is ready.
    Other,
}

/// One entry in the keymap.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Binding {
    /// Whether ctrl is held.
    pub ctrl: bool,
    /// Whether alt is held.
    pub alt: bool,
    /// The key string (e.g. `"t"`, `"escape"`, `"j"`).
    pub key: &'static str,
    /// What this key does.
    pub action: Action,
    /// Tier: determines when this binding is active.
    pub tier: KeyTier,
}

/// Every user-visible action merida can dispatch.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Action {
    /// Enter tasklist full-screen mode (or return to chat if already in tasklist).
    ToggleTasklist,
    /// Open the command palette.
    TogglePalette,
    /// Return to chat mode from any overlay.
    ExitMode,
    /// Move selection down.
    MoveDown,
    /// Move selection up.
    MoveUp,
    /// Expand / collapse selected item.
    ToggleExpand,
    /// Send the composer draft.
    Send,
    /// Open or close the settings menu.
    ToggleSettings,
    /// Open or close the provider and model chooser.
    ToggleModelChooser,
}

/// The full binding table.  Every inner-circle key MUST appear before any
/// other key with the same (ctrl, alt, key) signature so `lookup` picks the
/// inner-circle entry.
pub const BINDINGS: &[Binding] = &[
    // ── inner circle ──────────────────────────────────────────────────────
    Binding {
        ctrl: true,
        alt: false,
        key: "t",
        action: Action::ToggleTasklist,
        tier: KeyTier::InnerCircle,
    },
    Binding {
        ctrl: true,
        alt: false,
        key: "p",
        action: Action::TogglePalette,
        tier: KeyTier::InnerCircle,
    },
    Binding {
        ctrl: false,
        alt: true,
        key: "m",
        action: Action::ToggleModelChooser,
        tier: KeyTier::InnerCircle,
    },
    // ── other ─────────────────────────────────────────────────────────────
    Binding {
        ctrl: false,
        alt: false,
        key: "escape",
        action: Action::ExitMode,
        tier: KeyTier::Other,
    },
    Binding {
        ctrl: false,
        alt: false,
        key: "j",
        action: Action::MoveDown,
        tier: KeyTier::Other,
    },
    Binding {
        ctrl: false,
        alt: false,
        key: "down",
        action: Action::MoveDown,
        tier: KeyTier::Other,
    },
    Binding {
        ctrl: false,
        alt: false,
        key: "k",
        action: Action::MoveUp,
        tier: KeyTier::Other,
    },
    Binding {
        ctrl: false,
        alt: false,
        key: "up",
        action: Action::MoveUp,
        tier: KeyTier::Other,
    },
    Binding {
        ctrl: false,
        alt: false,
        key: "enter",
        action: Action::ToggleExpand,
        tier: KeyTier::Other,
    },
    // ── gap-5: settings menu (ctrl-,) ─────────────────────────────────────
    // Not in the KEYBINDINGS-REQS.md keymap v1; ctrl-comma is the standard
    // settings shortcut (VSCode, Chrome) and does not clash with any tier.
    Binding {
        ctrl: true,
        alt: false,
        key: ",",
        action: Action::ToggleSettings,
        tier: KeyTier::Other,
    },
];

/// Look up an action for a key event.  Returns `None` when the key is
/// not bound.
#[must_use]
pub fn lookup(ctrl: bool, alt: bool, key: &str) -> Option<&'static Binding> {
    BINDINGS
        .iter()
        .find(|b| b.ctrl == ctrl && b.alt == alt && b.key == key)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn ctrl_t_is_inner_circle() {
        let b = lookup(true, false, "t").expect("ctrl-t must be bound");
        assert_eq!(b.action, Action::ToggleTasklist);
        assert_eq!(b.tier, KeyTier::InnerCircle);
    }

    #[test]
    fn alt_m_opens_the_model_chooser_from_the_first_frame() {
        let b = lookup(false, true, "m").expect("alt-m must be bound");
        assert_eq!(b.action, Action::ToggleModelChooser);
        assert_eq!(b.tier, KeyTier::InnerCircle);
    }

    #[test]
    fn escape_is_other() {
        let b = lookup(false, false, "escape").expect("escape must be bound");
        assert_eq!(b.action, Action::ExitMode);
        assert_eq!(b.tier, KeyTier::Other);
    }

    #[test]
    fn unbound_key_returns_none() {
        assert!(lookup(false, false, "z").is_none());
    }

    #[test]
    fn all_inner_circle_keys_are_unique() {
        let inner: Vec<_> = BINDINGS
            .iter()
            .filter(|b| b.tier == KeyTier::InnerCircle)
            .collect();
        for (i, a) in inner.iter().enumerate() {
            for b in inner.iter().skip(i + 1) {
                assert!(
                    !(a.ctrl == b.ctrl && a.alt == b.alt && a.key == b.key),
                    "duplicate inner-circle binding for ctrl={} alt={} key={}",
                    a.ctrl,
                    a.alt,
                    a.key
                );
            }
        }
    }
}
