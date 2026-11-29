//! Pins how the `component-api` and `component-mirror` commands read and write their baseline
//! files, through the real `xtask` binary run from the workspace root.

use std::{
    fs,
    path::{Path, PathBuf},
    process::{Command, Output},
};

fn workspace_root() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR"))
        .parent()
        .expect("xtask lives one level below the workspace root")
        .to_path_buf()
}

fn xtask(args: &[&str]) -> Output {
    Command::new(env!("CARGO_BIN_EXE_xtask"))
        .args(args)
        .current_dir(workspace_root())
        .output()
        .expect("run xtask")
}

fn stdout(output: &Output) -> String {
    assert!(
        output.status.success(),
        "xtask failed: {}",
        String::from_utf8_lossy(&output.stderr)
    );
    String::from_utf8(output.stdout.clone()).expect("utf-8 stdout")
}

/// Asserts that `--update-baseline` writes exactly the `--json` report plus one trailing `\n`,
/// creating missing parent directories on the way.
///
/// Catches a baseline writer that drops the trailing newline, switches to compact JSON or stops
/// creating the parent directory: every committed baseline would then show a whole-file diff on
/// the next refresh, or the refresh would fail on a fresh checkout path.
fn assert_update_writes_the_json_report(command: &str) {
    let dir = tempfile::tempdir().expect("temp dir");
    let target = dir.path().join("nested").join("baseline.json");
    let target_arg = target.to_str().expect("utf-8 temp path");

    let json = stdout(&xtask(&[command, "--json"]));
    let update = stdout(&xtask(&[
        command,
        "--update-baseline",
        "--baseline",
        target_arg,
    ]));

    let written = fs::read_to_string(&target).expect("baseline written");
    assert_eq!(written, json);
    assert!(written.ends_with("}\n") && !written.ends_with("\n\n"));
    assert!(update.contains(target_arg), "update output: {update}");
}

/// Asserts that `--check-baseline` against a missing file fails with the hint naming the
/// command that creates it.
///
/// Catches a baseline reader that loses or swaps the per-command hint, which is the only
/// guidance a contributor gets when the baseline path is wrong.
fn assert_missing_baseline_names_its_command(command: &str, expected_head: &str) {
    let dir = tempfile::tempdir().expect("temp dir");
    let missing = dir.path().join("missing.json");
    let missing_arg = missing.to_str().expect("utf-8 temp path");

    let output = xtask(&[command, "--check-baseline", "--baseline", missing_arg]);

    assert!(!output.status.success());
    let stderr = String::from_utf8_lossy(&output.stderr);
    let expected = format!(
        "{expected_head} {missing_arg}; run `cargo xtask {command} --update-baseline` first"
    );
    assert!(stderr.contains(&expected), "stderr: {stderr}");
}

/// Asserts that `--check-baseline` against a file that is not a report fails with
/// `parse <path>`.
///
/// Catches a reader that reports a malformed baseline as missing (or panics on it), sending the
/// contributor to regenerate a file that only needs fixing.
fn assert_malformed_baseline_reports_a_parse_error(command: &str) {
    let dir = tempfile::tempdir().expect("temp dir");
    let malformed = dir.path().join("malformed.json");
    fs::write(&malformed, "{ not json").expect("write malformed baseline");
    let malformed_arg = malformed.to_str().expect("utf-8 temp path");

    let output = xtask(&[command, "--check-baseline", "--baseline", malformed_arg]);

    assert!(!output.status.success());
    let stderr = String::from_utf8_lossy(&output.stderr);
    assert!(
        stderr.contains(&format!("parse {malformed_arg}")),
        "stderr: {stderr}"
    );
}

#[test]
fn component_api_update_writes_the_json_snapshot() {
    assert_update_writes_the_json_report("component-api");
}

#[test]
fn component_mirror_update_writes_the_json_report() {
    assert_update_writes_the_json_report("component-mirror");
}

#[test]
fn component_api_missing_baseline_names_its_command() {
    assert_missing_baseline_names_its_command("component-api", "read API baseline");
}

#[test]
fn component_mirror_missing_baseline_names_its_command() {
    assert_missing_baseline_names_its_command("component-mirror", "read baseline");
}

#[test]
fn component_api_malformed_baseline_reports_a_parse_error() {
    assert_malformed_baseline_reports_a_parse_error("component-api");
}

#[test]
fn component_mirror_malformed_baseline_reports_a_parse_error() {
    assert_malformed_baseline_reports_a_parse_error("component-mirror");
}
