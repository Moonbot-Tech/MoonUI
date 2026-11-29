//! Reading and writing the JSON baseline files the component guardrail commands compare against.

use std::{fs, path::Path};

use anyhow::{Context as _, Result};
use serde::{Serialize, de::DeserializeOwned};

/// Reads the baseline at `path`.
///
/// A missing or unreadable file fails with `read <what> <path>; run `cargo xtask <command>
/// --update-baseline` first`, so the contributor learns which command creates it; a file that
/// is not a valid report fails with `parse <path>`.
pub(crate) fn read_baseline<T: DeserializeOwned>(
    path: &Path,
    what: &str,
    command: &str,
) -> Result<T> {
    let text = fs::read_to_string(path).with_context(|| {
        format!(
            "read {what} {}; run `cargo xtask {command} --update-baseline` first",
            path.display()
        )
    })?;
    serde_json::from_str(&text).with_context(|| format!("parse {}", path.display()))
}

/// Writes `report` to `path` as pretty-printed JSON with one trailing newline, creating the
/// parent directories first.
pub(crate) fn write_baseline<T: Serialize>(path: &Path, report: &T) -> Result<()> {
    if let Some(parent) = path.parent() {
        fs::create_dir_all(parent).with_context(|| format!("create {}", parent.display()))?;
    }
    let json = serde_json::to_string_pretty(report)?;
    fs::write(path, format!("{json}\n")).with_context(|| format!("write {}", path.display()))
}
