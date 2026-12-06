use super::{crate_name_from_path, is_internal_crate, moon_package_name, transform_crate};

/// Catches `moon_package_name` leaving underscores in a Zed crate name, which
/// would publish `http_client` as `moon-http_client` and miss the renamed crate.
#[test]
fn moon_package_name_turns_underscores_into_hyphens() {
    assert_eq!(moon_package_name("http_client"), "moon-http-client");
    assert_eq!(moon_package_name("util_macros"), "moon-util-macros");
}

/// Catches widening the exact `gpui` rename to every name that starts with
/// `gpui`, which would publish `gpui_macros` as `moon-gpui` and collide with
/// the core crate.
#[test]
fn moon_package_name_does_not_collapse_gpui_siblings() {
    assert_eq!(moon_package_name("gpui_macros"), "moon-gpui-macros");
}

/// Catches `crate_name_from_path` keeping the parent of a nested extraction
/// entry, which would write a workspace member for `refineable` instead of
/// `derive_refineable`.
#[test]
fn crate_name_from_path_uses_the_leaf_of_a_nested_entry() {
    assert_eq!(
        crate_name_from_path("refineable/derive_refineable"),
        "derive_refineable"
    );
    assert_eq!(crate_name_from_path("tooling/perf"), "perf");
}

/// Catches `is_internal_crate` comparing a dependency to the full extraction
/// path, which would leave `derive_refineable` and `perf` as external
/// dependencies instead of rewriting them to Moon packages.
#[test]
fn is_internal_crate_matches_the_leaf_of_a_nested_entry() {
    assert!(is_internal_crate("derive_refineable"));
    assert!(is_internal_crate("perf"));
    assert!(!is_internal_crate("serde"));
}

/// Catches `is_internal_crate` treating a parent directory as a crate, which
/// would rewrite a dependency named `tooling` even though only `perf` is
/// extracted from that directory.
#[test]
fn is_internal_crate_rejects_a_directory_prefix() {
    assert!(!is_internal_crate("tooling"));
    assert!(is_internal_crate("refineable"));
}

/// Copies one fake Zed crate at `crate_path` through `transform_crate` and returns the output tree.
///
/// The fake crate has a bare manifest and one source file, so no dependency rewrite runs.
fn transform_fake_crate(crate_path: &str) -> tempfile::TempDir {
    let zed_dir = tempfile::tempdir().expect("zed tempdir");
    let src_dir = if crate_path.starts_with("tooling/") {
        zed_dir.path().join(crate_path)
    } else {
        zed_dir.path().join("crates").join(crate_path)
    };
    std::fs::create_dir_all(src_dir.join("src")).expect("create fake crate");
    let leaf = crate_path.rsplit('/').next().expect("leaf name");
    std::fs::write(
        src_dir.join("Cargo.toml"),
        format!("[package]\nname = \"{leaf}\"\nversion = \"0.1.0\"\nedition = \"2024\"\n"),
    )
    .expect("write fake manifest");
    std::fs::write(src_dir.join("src/lib.rs"), "// fake\n").expect("write fake source");

    let output_dir = tempfile::tempdir().expect("output tempdir");
    transform_crate(
        zed_dir.path(),
        output_dir.path(),
        crate_path,
        &Default::default(),
        "v0.185.0",
        true,
    )
    .expect("transform fake crate");
    output_dir
}

/// Catches `transform_crate` naming a nested extraction entry after its full
/// path, which would write `refineable/derive_refineable` to a
/// `moon-refineable/derive-refineable` directory instead of the
/// `crates/moon-derive-refineable` this repository ships.
#[test]
fn transform_crate_writes_a_nested_entry_under_its_leaf_package() {
    let output = transform_fake_crate("refineable/derive_refineable");
    let dest = output.path().join("moon-derive-refineable");

    let manifest = std::fs::read_to_string(dest.join("Cargo.toml")).expect("moved manifest");
    assert!(manifest.contains("name = \"moon-derive-refineable\""));
    assert!(dest.join("src/lib.rs").is_file());
    assert!(dest.join("LICENSE-APACHE").is_file());
    assert!(!output.path().join("moon-refineable").exists());
}

/// Catches `transform_crate` resolving a `tooling/` entry under `crates/` or
/// naming it after its directory, which would fail to find Zed's `tooling/perf`
/// or write it somewhere other than `crates/moon-perf`.
#[test]
fn transform_crate_reads_a_tooling_entry_and_names_it_after_its_leaf() {
    let output = transform_fake_crate("tooling/perf");
    let dest = output.path().join("moon-perf");

    let manifest = std::fs::read_to_string(dest.join("Cargo.toml")).expect("moved manifest");
    assert!(manifest.contains("name = \"moon-perf\""));
    assert!(!output.path().join("moon-tooling").exists());
}
