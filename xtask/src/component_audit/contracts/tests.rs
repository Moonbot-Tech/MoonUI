//! Characterization tests for the issue-list contract checks built by `contract_checks`.

use std::{fs, path::Path};

use super::{collect_rust_tests, contract_checks};
use crate::component_audit::{ContractCheck, ContractSeverity, ContractStatus, ContractVerifier};

/// Gallery pages whose dark/light goldens the audit requires, in the audit's listed order.
const GALLERY_PAGES: &[&str] = &[
    "Controls",
    "Inputs",
    "Data",
    "Overlays",
    "Layout",
    "NewControls",
    "Composites",
    "Stateful",
    "Checkboxes",
    "Toggles",
];

/// Every golden file name the audit expects, dark theme first, pages in listed order.
fn golden_names() -> Vec<String> {
    ["Dark", "Light"]
        .iter()
        .flat_map(|theme| {
            GALLERY_PAGES
                .iter()
                .map(move |page| format!("{theme}-{page}.png"))
        })
        .collect()
}

/// Writes `text` to `root/rel`, creating parent directories.
fn write(root: &Path, rel: &str, text: &str) -> anyhow::Result<()> {
    let path = root.join(rel);
    fs::create_dir_all(path.parent().expect("fixture path has a parent"))?;
    fs::write(path, text)?;
    Ok(())
}

/// Writes the minimal workspace `contract_checks` reads: the manifest, the mirror baseline, the
/// gallery source, and empty files for every other source it scans.
fn write_fixture(root: &Path, manifest: &str, mirror_baseline: &str) -> anyhow::Result<()> {
    write(
        root,
        "crates/moon-ui-components/component-manifest.json",
        manifest,
    )?;
    write(root, "docs/component-mirror-baseline.json", mirror_baseline)?;
    for rel in [
        "crates/moon-ui-components/src/moon/data_table.rs",
        "crates/moon-ui-components/src/moon/context_menu.rs",
        "crates/moon-ui-components/src/root.rs",
        "crates/moon-ui-components/src/moon/root.rs",
        "crates/moon-ui/src/lib.rs",
        "crates/moon-ui-gallery/src/main.rs",
        "tools/capture-gallery-snapshots.ps1",
    ] {
        write(root, rel, "")?;
    }
    Ok(())
}

/// Returns the check with `id`, failing the test when the audit did not produce it.
fn check<'a>(checks: &'a [ContractCheck], id: &str) -> &'a ContractCheck {
    checks
        .iter()
        .find(|check| check.id == id)
        .unwrap_or_else(|| panic!("contract check {id} was not produced"))
}

/// Builds the expected check for comparison.
fn expected(
    id: &str,
    status: ContractStatus,
    verifier: ContractVerifier,
    details: &str,
) -> ContractCheck {
    ContractCheck {
        id: id.to_string(),
        status,
        severity: ContractSeverity::Critical,
        verifier,
        details: details.to_string(),
    }
}

/// Pins the four issue-list checks on a workspace with no issues: each passes with its fixed
/// reviewed sentence. Catches a refactor that swaps a pass sentence, a verifier or a severity, which
/// would rewrite the committed audit baseline's details and hide the change in a refresh.
#[test]
fn issue_list_checks_pass_with_their_fixed_sentence_when_nothing_is_missing() -> anyhow::Result<()>
{
    let root = tempfile::tempdir()?;
    write_fixture(
        root.path(),
        r#"{"version": 1, "components": [{
            "concept": "widget", "class": "Forged", "behavior_source": "b", "theme_source": "t",
            "public_path": null, "upstream_ref": null, "fork_reason": null, "contracts": []
        }]}"#,
        r#"{"version": 1, "donor_root_provided": true, "entries": []}"#,
    )?;
    for name in golden_names() {
        write(
            root.path(),
            &format!("crates/moon-ui-gallery/snapshots/baseline/{name}"),
            "",
        )?;
    }

    let checks = contract_checks(root.path())?;

    assert_eq!(
        check(&checks, "mirror.class_matches_donor_drift"),
        &expected(
            "mirror.class_matches_donor_drift",
            ContractStatus::Pass,
            ContractVerifier::StructuralSource,
            "Mirror components have zero donor drift; TrackedFork components have reviewed donor drift within manifest budget",
        )
    );
    assert_eq!(
        check(&checks, "gallery.manifest_coverage"),
        &expected(
            "gallery.manifest_coverage",
            ContractStatus::Pass,
            ContractVerifier::StructuralSource,
            "gallery coverage must include every public manifest component",
        )
    );
    assert_eq!(
        check(&checks, "gallery.visual_coverage"),
        &expected(
            "gallery.visual_coverage",
            ContractStatus::Pass,
            ContractVerifier::VisualGolden,
            "gallery dark/light golden snapshots must be committed for every gallery page",
        )
    );
    assert_eq!(
        check(&checks, "manifest.contracts_have_verifiers"),
        &expected(
            "manifest.contracts_have_verifiers",
            ContractStatus::Pass,
            ContractVerifier::StructuralSource,
            "every contract named by the component manifest has an audit verifier",
        )
    );
    Ok(())
}

/// Pins the four issue-list checks on a workspace with issues: each fails with its own prefix and
/// lists every issue in order, the drift check joined by `"; "` and the others by `", "`. Catches a
/// refactor that changes a prefix, a separator or the issue order, which a developer reads in the
/// audit's failure output.
#[test]
fn issue_list_checks_fail_listing_every_issue_with_their_own_separator() -> anyhow::Result<()> {
    let root = tempfile::tempdir()?;
    write_fixture(
        root.path(),
        r#"{"version": 1, "components": [
            {
                "concept": "widget", "class": "Mirror", "behavior_source": "b", "theme_source": "t",
                "public_path": "moon_ui::MoonWidget", "upstream_ref": null, "fork_reason": null,
                "contracts": ["widget.unverified"]
            },
            {
                "concept": "gadget", "class": "Forged", "behavior_source": "b", "theme_source": "t",
                "public_path": "moon_ui::MoonGadget", "upstream_ref": null, "fork_reason": null,
                "contracts": ["gadget.unverified"]
            }
        ]}"#,
        r#"{"version": 2, "donor_root_provided": false, "entries": [
            {"concept": "widget", "donor_changed_files": ["widget.rs"]}
        ]}"#,
    )?;

    let checks = contract_checks(root.path())?;

    assert_eq!(
        check(&checks, "mirror.class_matches_donor_drift"),
        &expected(
            "mirror.class_matches_donor_drift",
            ContractStatus::Fail,
            ContractVerifier::StructuralSource,
            "component class and donor drift are inconsistent: mirror baseline version 2 != audit version 1; mirror baseline was recorded without donor_root; widget is Mirror but has 1 donor-changed file(s): widget.rs",
        )
    );
    assert_eq!(
        check(&checks, "gallery.manifest_coverage"),
        &expected(
            "gallery.manifest_coverage",
            ContractStatus::Fail,
            ContractVerifier::StructuralSource,
            "gallery coverage is missing public manifest component(s): gadget (moon_ui::MoonGadget), widget (moon_ui::MoonWidget)",
        )
    );
    assert_eq!(
        check(&checks, "gallery.visual_coverage"),
        &expected(
            "gallery.visual_coverage",
            ContractStatus::Fail,
            ContractVerifier::VisualGolden,
            &format!(
                "missing committed gallery golden snapshot(s): {}",
                golden_names().join(", ")
            ),
        )
    );
    assert_eq!(
        check(&checks, "manifest.contracts_have_verifiers"),
        &expected(
            "manifest.contracts_have_verifiers",
            ContractStatus::Fail,
            ContractVerifier::StructuralSource,
            "manifest contract(s) without audit verifier: gadget.unverified, widget.unverified",
        )
    );
    Ok(())
}

/// An attribute wrapped over several lines still marks the function below it as a test, because
/// line breaks inside an attribute mean nothing to Rust. Catches reading only the attribute's first
/// line, which makes the audit report an existing contract test as missing.
#[test]
fn a_test_attribute_wrapped_over_several_lines_is_indexed() -> anyhow::Result<()> {
    let root = tempfile::tempdir()?;
    write(
        root.path(),
        "a.rs",
        "#[gpui::test(\n    iterations = 10\n)]\nfn wrapped() {}\n",
    )?;

    let index = collect_rust_tests(root.path())?;

    let test = index.tests.get("wrapped").expect("wrapped is indexed");
    assert_eq!((test.line, test.ignored), (4, false), "{index:?}");
    Ok(())
}

/// Brackets inside an attribute's strings, characters and comments do not open or close it, and an
/// attribute that never closes takes only its own line. Catches counting every bracket, which makes
/// one attribute swallow the tests below it or end too early and lose its own test.
#[test]
fn brackets_in_attribute_literals_and_comments_do_not_move_its_end() -> anyhow::Result<()> {
    let root = tempfile::tempdir()?;
    write(
        root.path(),
        "a.rs",
        r###"
#[ignore = "opens [ and \" quotes"]
#[test]
fn escaped_string() {}

#[doc = r#"a " and a ["#]
#[test]
fn raw_string() {}

#[gpui::test(
    // closes ]
    /* closes ] /* twice ] */ and ] */
    separator = ']',
    name = "]"
)]
fn wrapped_literals() {}

#[allow(dead_code /* [ */)]
#[test]
fn block_comment() { /* ] */ }

#[unclosed(
#[test]
fn after_unclosed() {}
"###,
    )?;

    let index = collect_rust_tests(root.path())?;

    let found = index
        .tests
        .iter()
        .map(|(name, test)| (name.as_str(), test.line, test.ignored))
        .collect::<Vec<_>>();
    assert_eq!(
        found,
        [
            ("after_unclosed", 24, false),
            ("block_comment", 20, false),
            ("escaped_string", 4, true),
            ("raw_string", 8, false),
            ("wrapped_literals", 16, false),
        ]
    );
    Ok(())
}
