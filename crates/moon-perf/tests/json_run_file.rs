//! Black-box test of `moon-perf <test binary> --json=<ident>`, run against the built binary.
//!
//! The profiler needs a test binary holding `#[perf]`-shaped test pairs. This file's own
//! test binary is that input: the two `sample__*` functions below are the pair.

use std::{fs, process::Command};

/// The benchmark half of the pair the profiler finds in this binary. It never runs
/// under the profiler, because its metadata puts it below the default threshold.
#[test]
#[allow(non_snake_case)]
fn sample__ZED_PERF_FN() {}

/// The metadata half of the pair, in the line format `#[perf]` generates. `fluff` is
/// below the profiler's default `iffy` threshold, so the pair is reported as skipped
/// and no Hyperfine installation is needed.
#[test]
#[allow(non_snake_case)]
fn sample__ZED_PERF_MDATA() {
    // The harness may leave the cursor after `test <name> ... `.
    println!();
    println!("ZED_MDATA_version 0");
    println!("ZED_MDATA_importance fluff");
    println!("ZED_MDATA_weight 7");
}

/// The crate docs promise that `--json=blah` creates `.perf-runs/blah.<crate>.json`, and
/// `compare` reads that directory. Catches saving anywhere but `.perf-runs` two levels
/// above `CARGO_MANIFEST_DIR` (say, dropping one `..`): `compare` would then no longer
/// find the runs `--json` saved.
///
/// Expected value by hand: the crate is this test binary's name without its hash, and
/// the single pair is recorded as skipped with the metadata printed above.
#[test]
fn a_json_run_is_saved_in_the_workspace_runs_dir() {
    let root = std::env::temp_dir().join(format!("moon-perf-json-{}", std::process::id()));
    let _ = fs::remove_dir_all(&root);
    let manifest_dir = root.join("crates").join("perf");
    fs::create_dir_all(&manifest_dir).unwrap();

    let out = Command::new(env!("CARGO_BIN_EXE_moon-perf"))
        .arg(std::env::current_exe().unwrap())
        .args(["--quiet", "--json=run"])
        .env("CARGO_MANIFEST_DIR", &manifest_dir)
        .output()
        .unwrap();
    assert!(
        out.status.success(),
        "profiling failed: {}",
        String::from_utf8_lossy(&out.stderr)
    );

    let saved = fs::read_to_string(root.join(".perf-runs").join("run.json_run_file.json")).unwrap();
    assert_eq!(
        saved,
        r#"{"tests":[["sample",{"version":0,"iterations":null,"importance":"Fluff","weight":7},{"Err":"Skipped"}]]}"#
    );
    let _ = fs::remove_dir_all(root);
}
