//! Black-box test of how `moon-perf <test binary>` reads the metadata half of a `#[perf]` pair.
//!
//! This file's own test binary is the profiled input: the two `sample__*` functions
//! below are the pair, printing exactly what `#[perf(fluff, weight = 7)]` expands to.

use std::{fs, process::Command};

/// The benchmark half of the pair. Its `fluff` metadata is below the profiler's default
/// threshold, so it is reported as skipped and no Hyperfine installation is needed.
#[test]
#[allow(non_snake_case)]
fn sample__ZED_PERF_FN() {}

/// The metadata half of the pair, with the lines and the order `#[perf]` generates.
/// Like the macro, it prints no line break before the first one.
#[test]
#[allow(non_snake_case)]
fn sample__ZED_PERF_MDATA() {
    println!("ZED_MDATA_ weight 7");
    println!("ZED_MDATA_ importance fluff");
    println!("ZED_MDATA_ version 0");
}

/// Catches accepting a metadata line only at the start of an output line again. With one
/// test thread libtest prints `test <name> ... ` before running the test, so the first
/// metadata line follows it on the same line; dropping that line silently turns the
/// declared weight 7 into the default 50 (or loses a declared iteration count).
///
/// Expected value by hand: the weight the metadata function above prints, 7.
#[test]
fn the_first_metadata_line_is_read_with_one_test_thread() {
    let root = std::env::temp_dir().join(format!("moon-perf-mdata-{}", std::process::id()));
    let _ = fs::remove_dir_all(&root);
    let manifest_dir = root.join("crates").join("perf");
    fs::create_dir_all(&manifest_dir).unwrap();

    let out = Command::new(env!("CARGO_BIN_EXE_moon-perf"))
        .arg(std::env::current_exe().unwrap())
        .args(["--quiet", "--json=run"])
        .env("CARGO_MANIFEST_DIR", &manifest_dir)
        .env("RUST_TEST_THREADS", "1")
        .output()
        .unwrap();
    assert!(
        out.status.success(),
        "profiling failed: {}",
        String::from_utf8_lossy(&out.stderr)
    );

    let saved =
        fs::read_to_string(root.join(".perf-runs").join("run.metadata_lines.json")).unwrap();
    assert_eq!(
        saved,
        r#"{"tests":[["sample",{"version":0,"iterations":null,"importance":"Fluff","weight":7},{"Err":"Skipped"}]]}"#
    );
    let _ = fs::remove_dir_all(root);
}
