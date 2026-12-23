//! Run records. One run = one recorded test session, stored in `tmp/runs/<id>/`:
//! `run.json` plus one PNG and one a11y tree JSON per step.
//!
//! `run.json` is rewritten (atomically) after every step so a viewer can follow a run live.
//! File names inside `run.json` are relative to the run directory.

use std::fs;
use std::io;
use std::path::{Path, PathBuf};

use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum StepResult {
    Pass,
    Fail,
    Unverified,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Step {
    pub name: String,
    pub keys: String,
    pub expected: String,
    pub result: StepResult,
    pub screenshot: Option<String>,
    pub a11y: Option<String>,
    pub note: String,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Run {
    pub id: String,
    pub git_sha: String,
    pub binary: String,
    pub date: String,
    pub host: String,
    pub env: String,
    pub steps: Vec<Step>,
}

/// What the caller knows about the run before the first step.
#[derive(Debug, Clone)]
pub struct RunMeta {
    pub git_sha: String,
    pub binary: String,
    pub date: String,
    pub host: String,
    pub env: String,
}

/// What the caller hands over for one step. Files are written by the writer.
#[derive(Debug, Clone, Default)]
pub struct StepInput<'a> {
    pub name: &'a str,
    pub keys: &'a str,
    pub expected: &'a str,
    pub result: Option<StepResult>,
    pub png: Option<&'a [u8]>,
    pub a11y_json: Option<&'a str>,
    pub note: &'a str,
}

const HOME_ROW: [char; 7] = ['a', 's', 'd', 'f', 'j', 'k', 'l'];

/// Human-ish run id: four home-row letters from a hash of `seed`, then the date (`asdf-2026-12-23`).
pub fn run_id(seed: &str, date: &str) -> String {
    // FNV-1a, so the id is stable across Rust versions.
    let mut hash: u64 = 0xcbf2_9ce4_8422_2325;
    for byte in seed.bytes().chain(date.bytes()) {
        hash ^= u64::from(byte);
        hash = hash.wrapping_mul(0x0000_0100_0000_01b3);
    }
    let code: String = (0..4)
        .map(|i| HOME_ROW[((hash >> (i * 8)) % HOME_ROW.len() as u64) as usize])
        .collect();
    format!("{code}-{date}")
}

pub struct RunWriter {
    dir: PathBuf,
    run: Run,
}

impl RunWriter {
    /// Creates `<base>/<id>/` and writes an empty `run.json`.
    pub fn new(base: &Path, meta: RunMeta) -> io::Result<Self> {
        let id = run_id(&format!("{}{}", meta.git_sha, meta.binary), &meta.date);
        Self::with_id(base, id, meta)
    }

    pub fn with_id(base: &Path, id: String, meta: RunMeta) -> io::Result<Self> {
        let dir = base.join(&id);
        fs::create_dir_all(&dir)?;
        let run = Run {
            id,
            git_sha: meta.git_sha,
            binary: meta.binary,
            date: meta.date,
            host: meta.host,
            env: meta.env,
            steps: Vec::new(),
        };
        let writer = Self { dir, run };
        writer.flush()?;
        Ok(writer)
    }

    pub fn dir(&self) -> &Path {
        &self.dir
    }

    pub fn run(&self) -> &Run {
        &self.run
    }

    /// Appends a step, writes its files, and rewrites `run.json`.
    /// A missing `result` is recorded as `unverified`.
    pub fn step(&mut self, input: StepInput<'_>) -> io::Result<&Step> {
        let number = self.run.steps.len() + 1;
        let stem = format!("{number:02}-{}", slug(input.name));
        let screenshot = match input.png {
            Some(bytes) => {
                let file = format!("{stem}.png");
                fs::write(self.dir.join(&file), bytes)?;
                Some(file)
            }
            None => None,
        };
        let a11y = match input.a11y_json {
            Some(json) => {
                let file = format!("{stem}.a11y.json");
                fs::write(self.dir.join(&file), json)?;
                Some(file)
            }
            None => None,
        };
        self.run.steps.push(Step {
            name: input.name.to_owned(),
            keys: input.keys.to_owned(),
            expected: input.expected.to_owned(),
            result: input.result.unwrap_or(StepResult::Unverified),
            screenshot,
            a11y,
            note: input.note.to_owned(),
        });
        self.flush()?;
        Ok(self.run.steps.last().expect("just pushed"))
    }

    fn flush(&self) -> io::Result<()> {
        let json = serde_json::to_string_pretty(&self.run).map_err(io::Error::other)?;
        let tmp = self.dir.join("run.json.tmp");
        fs::write(&tmp, json + "\n")?;
        fs::rename(tmp, self.dir.join("run.json"))
    }
}

fn slug(name: &str) -> String {
    let mut out = String::new();
    for ch in name.chars() {
        if ch.is_ascii_alphanumeric() {
            out.push(ch.to_ascii_lowercase());
        } else if !out.ends_with('-') && !out.is_empty() {
            out.push('-');
        }
    }
    out.trim_end_matches('-').to_owned()
}
