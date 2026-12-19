//! Release drop identity, read at run time from the `BUILD.txt` stamped next
//! to the binary. Absent (cargo run, target/) means a dev build.

use std::fs;

/// Name shown when no `BUILD.txt` sits next to the executable.
const DEV_NAME: &str = "dev";

/// What the status bar shows about the running build.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct BuildInfo {
    /// Two-word release name, or `dev`.
    pub name: String,
    /// First 7 characters of the build commit, when stamped.
    pub commit: Option<String>,
    /// Release version, when stamped.
    pub version: Option<String>,
}

impl BuildInfo {
    /// The build identity used when no `BUILD.txt` is found.
    #[must_use]
    pub fn dev() -> Self {
        Self {
            name: DEV_NAME.to_owned(),
            commit: None,
            version: None,
        }
    }

    /// Read `BUILD.txt` from the running binary's directory; `dev` when
    /// it is missing, unreadable, or has no name line.
    #[must_use]
    pub fn load_next_to_exe() -> Self {
        std::env::current_exe()
            .ok()
            .and_then(|exe| fs::read_to_string(exe.parent()?.join("BUILD.txt")).ok())
            .and_then(|contents| parse_build_name(&contents))
            .unwrap_or_else(Self::dev)
    }

    /// Status bar text, e.g. `build: eleven-purple`.
    #[must_use]
    pub fn label(&self) -> String {
        format!("build: {}", self.name)
    }
}

/// Parse the `# name:`, `# commit:` and `# version:` lines of a `BUILD.txt`.
/// `None` when there is no non-empty name line. Other lines are ignored.
#[must_use]
pub fn parse_build_name(contents: &str) -> Option<BuildInfo> {
    let field = |key: &str| {
        contents.lines().find_map(|line| {
            let value = line
                .trim()
                .strip_prefix('#')?
                .trim_start()
                .strip_prefix(key)?;
            let value = value.strip_prefix(':')?.trim();
            (!value.is_empty()).then(|| value.to_owned())
        })
    };
    Some(BuildInfo {
        name: field("name")?,
        commit: field("commit").map(|sha| sha.chars().take(7).collect()),
        version: field("version"),
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_name_commit_and_version_and_ignores_other_lines() {
        let text = "# commit: af47bd55bb61fd4124b34c70f1f2e0e1bad34574\n# branch: release/next\n# version: 0.10.8\n431aaa4c  prime-agent\n# name: eleven-purple\n";
        assert_eq!(
            parse_build_name(text),
            Some(BuildInfo {
                name: "eleven-purple".to_owned(),
                commit: Some("af47bd5".to_owned()),
                version: Some("0.10.8".to_owned()),
            })
        );
    }

    #[test]
    fn missing_or_empty_name_is_none() {
        assert_eq!(parse_build_name("# version: 1\nabc  pa-merida\n"), None);
        assert_eq!(parse_build_name("# name:   \n"), None);
    }

    #[test]
    fn crlf_line_endings_parse() {
        let info = parse_build_name("# version: 1\r\n# name: eleven-purple\r\n").expect("name");
        assert_eq!(info.name, "eleven-purple");
    }

    #[test]
    fn label_reads_build_name() {
        assert_eq!(BuildInfo::dev().label(), "build: dev");
    }
}
