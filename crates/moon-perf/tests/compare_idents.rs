//! Black-box tests of `moon-perf compare`, run against the built binary.
//!
//! The binary resolves its `.perf-runs` directory as `$CARGO_MANIFEST_DIR/../../.perf-runs`
//! at runtime, so each test points that variable into its own scratch tree.

use std::{
    fs,
    path::{Path, PathBuf},
    process::Command,
};

/// One saved run holding a single successful `Average` test, `bench`, that ran
/// `iterations` iterations with the given mean wall time in milliseconds.
fn run_json(iterations: usize, mean_ms: u32) -> String {
    format!(
        r#"{{"tests":[["bench",{{"version":0,"iterations":{iterations},"importance":"Average","weight":50}},{{"Ok":{{"mean":{{"secs":0,"nanos":{nanos}}},"stddev":{{"secs":0,"nanos":0}}}}}}]]}}"#,
        nanos = mean_ms * 1_000_000,
    )
}

/// Creates a fresh scratch workspace for one test and returns the fake
/// `CARGO_MANIFEST_DIR` (two levels below the workspace) and its `.perf-runs`.
fn scratch(test: &str) -> (PathBuf, PathBuf) {
    let root =
        std::env::temp_dir().join(format!("moon-perf-compare-{test}-{}", std::process::id()));
    let _ = fs::remove_dir_all(&root);
    let manifest_dir = root.join("crates").join("perf");
    let runs_dir = root.join(".perf-runs");
    fs::create_dir_all(&manifest_dir).unwrap();
    fs::create_dir_all(&runs_dir).unwrap();
    (manifest_dir, runs_dir)
}

/// Runs `moon-perf compare <new> <old>` and returns its stdout.
fn compare(manifest_dir: &Path, new: &str, old: &str) -> String {
    let out = Command::new(env!("CARGO_BIN_EXE_moon-perf"))
        .args(["compare", new, old])
        .env("CARGO_MANIFEST_DIR", manifest_dir)
        .output()
        .unwrap();
    assert!(
        out.status.success(),
        "compare failed: {}",
        String::from_utf8_lossy(&out.stderr)
    );
    String::from_utf8(out.stdout).unwrap()
}

/// The crate docs promise that a run `ident` is the files `.perf-runs/ident.*.json`.
/// Catches matching files by a bare `starts_with(ident)` again: with the old run
/// named `main` and the new one `main-fix`, `main-fix.gpui.json` also starts with
/// `main`, so the new run is read as part of the old one and the report says
/// `(no matching tests)` instead of comparing the two runs.
///
/// Expected value by hand: both runs do 3 iterations; the new mean is 1 ms and
/// the old 2 ms, so the new run does 3000 / 1500 = 2x the iterations per second,
/// a +100% shift, printed as an improvement `↑ 100.0%` in every column.
#[test]
fn an_old_ident_that_prefixes_the_new_one_keeps_the_runs_apart() {
    let (manifest_dir, runs_dir) = scratch("prefix");
    fs::write(runs_dir.join("main.gpui.json"), run_json(3, 2)).unwrap();
    fs::write(runs_dir.join("main-fix.gpui.json"), run_json(3, 1)).unwrap();

    let report = compare(&manifest_dir, "main-fix", "main");

    assert!(
        report.contains("| average | ↑ 100.0% | ↑ 100.0% | ↑ 100.0% |"),
        "unexpected report:\n{report}"
    );
    let _ = fs::remove_dir_all(manifest_dir.join("..").join(".."));
}

/// `--json=ident` accepts any file-name-safe ident, so a version-style ident
/// such as `v0.2` writes `v0.2.gpui.json`. Catches taking the crate from the
/// second dot-separated part again: that reads `2` as the crate and then
/// panics on `gpui` where it expects `json`, so `compare v0.2 v0.1` crashes.
///
/// Expected value by hand: the same 2 ms -> 1 ms over 3 iterations as above,
/// a +100% shift.
#[test]
fn an_ident_with_dots_is_compared() {
    let (manifest_dir, runs_dir) = scratch("dots");
    fs::write(runs_dir.join("v0.1.gpui.json"), run_json(3, 2)).unwrap();
    fs::write(runs_dir.join("v0.2.gpui.json"), run_json(3, 1)).unwrap();

    let report = compare(&manifest_dir, "v0.2", "v0.1");

    assert!(
        report.contains("| average | ↑ 100.0% | ↑ 100.0% | ↑ 100.0% |"),
        "unexpected report:\n{report}"
    );
    let _ = fs::remove_dir_all(manifest_dir.join("..").join(".."));
}

/// The crate docs promise that all files matching `.perf-runs/ident.*.json` are
/// considered for each ident passed in. Catches picking the run a file belongs to
/// with `if old .. else if new` again: with one ident on both sides the new run
/// stays empty and the report says `(no matching tests)`.
///
/// Expected value by hand: both sides do 3 iterations in 2 ms, 1500 per second,
/// so the shift is 1500 / 1500 - 1 = 0 in every column.
#[test]
fn a_run_compared_with_itself_matches_every_test() {
    let (manifest_dir, runs_dir) = scratch("same");
    fs::write(runs_dir.join("a.gpui.json"), run_json(3, 2)).unwrap();

    let report = compare(&manifest_dir, "a", "a");

    assert!(
        report.contains("| average | ±↓ 0.0% | ±↓ 0.0% | ±↓ 0.0% |"),
        "unexpected report:\n{report}"
    );
    let _ = fs::remove_dir_all(manifest_dir.join("..").join(".."));
}
