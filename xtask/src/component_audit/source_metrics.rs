//! Source-hygiene metric collection and Rust source scanning helpers.

use std::path::Path;

use anyhow::Result;
use walkdir::WalkDir;

use super::{MetricPolicy, SourceHit, SourceMetric, normalize_path, read};

#[cfg(test)]
mod tests;

/// Collects the sorted source-hygiene metrics for the audited workspace.
pub(super) fn source_metrics(root: &Path) -> Result<Vec<SourceMetric>> {
    let src = root.join("crates/moon-ui-components/src");
    let moon_src = src.join("moon");
    let facade = root.join("crates/moon-ui/src/lib.rs");

    let mut metrics = vec![
        metric(
            "moon_skin_palette_usages",
            MetricPolicy::MustNotIncrease,
            scan_contains(&src, "MoonSkinPalette")?,
        ),
        metric(
            "moon_color_usages",
            MetricPolicy::MustNotIncrease,
            scan_contains(&src, "moon_color(")?,
        ),
        metric(
            "facade_public_component_slurp",
            MetricPolicy::MustNotIncrease,
            scan_file_contains(&facade, "pub use gpui_component::*")?,
        ),
        metric(
            "facade_components_escape_hatch",
            MetricPolicy::MustNotIncrease,
            scan_file_contains(&facade, "pub mod components")?,
        ),
        metric(
            "facade_raw_gpui_exports",
            MetricPolicy::MustNotIncrease,
            scan_facade_raw_gpui_exports(&facade)?,
        ),
        metric(
            "raw_hex_in_moon_runtime",
            MetricPolicy::MustNotIncrease,
            scan_raw_hex_in_moon(&moon_src)?,
        ),
        metric(
            "raw_hex_in_moon_base_runtime",
            MetricPolicy::MustNotIncrease,
            scan_raw_hex_in_moon_base(&src)?,
        ),
        metric(
            "noop_public_api_markers",
            MetricPolicy::MustNotIncrease,
            scan_noop_markers(&src)?,
        ),
    ];
    metrics.sort_by(|a, b| a.id.cmp(&b.id));
    Ok(metrics)
}

/// Construct one source metric from its policy and sorted hits.
fn metric(id: &str, policy: MetricPolicy, hits: Vec<SourceHit>) -> SourceMetric {
    SourceMetric {
        id: id.to_string(),
        count: hits.len(),
        policy,
        hits,
    }
}

/// Scan Rust sources below a root for lines containing one literal needle.
fn scan_contains(root: &Path, needle: &str) -> Result<Vec<SourceHit>> {
    scan_files(root, |line| line.contains(needle))
}

/// Scan one UTF-8 source file for lines containing one literal needle.
fn scan_file_contains(path: &Path, needle: &str) -> Result<Vec<SourceHit>> {
    let text = read(path)?;
    Ok(text
        .lines()
        .enumerate()
        .filter(|(_, line)| line.contains(needle))
        .map(|(ix, line)| SourceHit {
            file: normalize_path(path),
            line: ix + 1,
            text: line.trim().to_string(),
        })
        .collect())
}

/// Find facade re-exports that expose raw base-component APIs.
fn scan_facade_raw_gpui_exports(path: &Path) -> Result<Vec<SourceHit>> {
    let text = read(path)?;
    Ok(text
        .lines()
        .enumerate()
        .filter_map(|(ix, line)| {
            let trimmed = line.trim();
            if !trimmed.starts_with("pub use gpui_component::") {
                return None;
            }
            let allowed = trimmed == "pub use gpui_component::moon::*;"
                || trimmed == "pub use gpui_component::moon::foundation::*;";
            (!allowed).then(|| SourceHit {
                file: normalize_path(path),
                line: ix + 1,
                text: trimmed.to_string(),
            })
        })
        .collect())
}

/// Find unapproved raw color literals in Moon-owned component sources.
fn scan_raw_hex_in_moon(root: &Path) -> Result<Vec<SourceHit>> {
    let token_sources: Vec<String> = RAW_HEX_TOKEN_SOURCES
        .iter()
        .map(|file| normalize_path(&root.join(file)))
        .collect();
    let mut hits = scan_files(root, is_raw_hex_line)?;
    hits.retain(|hit| !token_sources.contains(&hit.file));
    Ok(hits)
}

/// Return whether one source line paints an unapproved raw colour literal: it calls `rgb(0x`,
/// `rgba(0x`, `rgba_from(0x` or `hsla(0x`, is not a whole-line `//` comment, and carries no
/// `MOON-ONEOFF` tag. Both raw-hex metrics count lines by this one rule.
fn is_raw_hex_line(line: &str) -> bool {
    let trimmed = line.trim();
    if trimmed.starts_with("//") || trimmed.contains("MOON-ONEOFF") {
        return false;
    }
    trimmed.contains("rgb(0x")
        || trimmed.contains("rgba(0x")
        || trimmed.contains("rgba_from(0x")
        || trimmed.contains("hsla(0x")
}

/// Moon source files that define colour tokens, where hex literals are the content rather than a
/// component painting a raw colour.
///
/// Paths are relative to `crates/moon-ui-components/src/moon` and matched exactly, so a component
/// module that happens to share a file name elsewhere in the tree is still audited. `tokens.rs`
/// needs no entry: its palette constants are bare integers (`shell: 0x131416`) the scan never
/// matches. The primitive colour scales are built with `MoonColor::rgb(0x..)` because they carry
/// alpha, and would otherwise count as hundreds of component-level raw colours; the colour modes
/// write the few roles with no scale step behind them, such as shadows at a set opacity, the same
/// way.
const RAW_HEX_TOKEN_SOURCES: &[&str] = &["primitives.rs", "colors/modes.rs"];

/// Find unapproved raw color literals in the audited inherited base components.
fn scan_raw_hex_in_moon_base(src: &Path) -> Result<Vec<SourceHit>> {
    let files = [
        "checkbox.rs",
        "input/input.rs",
        "label.rs",
        "radio.rs",
        "slider.rs",
        "table/table.rs",
    ];
    let mut hits = Vec::new();
    for file in files {
        let path = src.join(file);
        let text = read(&path)?;
        hits.extend(
            text.lines()
                .enumerate()
                .filter(|(_, line)| is_raw_hex_line(line))
                .map(|(ix, line)| SourceHit {
                    file: normalize_path(&path),
                    line: ix + 1,
                    text: line.trim().to_string(),
                }),
        );
    }
    Ok(hits)
}

/// Find builder methods that accept parameters but leave the component unchanged.
///
/// A signature is read from its one physical line or, when rustfmt wrapped it one parameter per
/// line, through [`wrapped_builder_signature`]; either way the hit is reported at the `pub fn`
/// line. A wrapped signature inside a block comment that starts its own line is not code and is
/// skipped.
fn scan_noop_markers(root: &Path) -> Result<Vec<SourceHit>> {
    let mut hits = scan_files(root, |line| {
        let trimmed = line.trim();
        trimmed.contains("let _ = self.")
            || trimmed.contains("let _tone = self.")
            || trimmed.contains("let _variant = self.")
            || trimmed.contains("let _input_id = self.")
    })?;

    for entry in WalkDir::new(root).into_iter().filter_entry(|entry| {
        let name = entry.file_name().to_string_lossy();
        name != "target" && name != ".git"
    }) {
        let entry = entry?;
        if !entry.file_type().is_file()
            || entry.path().extension().and_then(|e| e.to_str()) != Some("rs")
        {
            continue;
        }

        let text = read(entry.path())?;
        let lines = text.lines().collect::<Vec<_>>();
        let mut comment_depth = 0;
        for (ix, line) in lines.iter().enumerate() {
            let trimmed = line.trim();
            if comment_depth > 0 || trimmed.starts_with("/*") {
                comment_depth = block_comment_depth_after(trimmed, comment_depth);
            }

            let wrapped = if comment_depth > 0 {
                None
            } else {
                wrapped_builder_signature(&lines, ix)
            };
            let (signature, body_ix) = match &wrapped {
                Some((joined, close_ix)) => (joined.as_str(), *close_ix),
                None => (trimmed, ix),
            };
            if !signature.starts_with("pub fn ")
                || !signature.contains("(self, _")
                || !signature.ends_with("-> Self {")
            {
                continue;
            }

            let Some(param) = underscore_self_param(signature) else {
                continue;
            };
            if !function_body_uses_param(&lines, body_ix, &param) {
                hits.push(SourceHit {
                    file: normalize_path(entry.path()),
                    line: ix + 1,
                    text: signature.to_string(),
                });
            }
        }
    }

    Ok(hits)
}

/// Return the block-comment nesting depth after `line`, given the depth before it.
///
/// Rust block comments nest, so an inner `*/` does not end the outer comment. Reading stops once the
/// depth returns to zero: whatever follows on the line is code.
fn block_comment_depth_after(line: &str, mut depth: usize) -> usize {
    let mut rest = line;
    loop {
        match (rest.find("/*"), rest.find("*/")) {
            (Some(open), close) if close.is_none_or(|close| open < close) => {
                depth += 1;
                rest = &rest[open + 2..];
            }
            (_, Some(close)) => {
                depth = depth.saturating_sub(1);
                if depth == 0 {
                    return 0;
                }
                rest = &rest[close + 2..];
            }
            _ => return depth,
        }
    }
}

/// Join a builder signature that rustfmt wrapped one parameter per line into one line.
///
/// Returns the joined text and the index of the line holding the body's opening brace, or `None`
/// when the line at `start` does not open such a signature. Only the layout rustfmt writes is
/// accepted, so that text which merely resembles a signature never borrows a later function's
/// lines: a `pub fn` line ending with `(`, then lines indented deeper than it, then `) -> Self {`
/// back at its own indentation. Blank lines and `//` comments are left out of the joined text.
fn wrapped_builder_signature(lines: &[&str], start: usize) -> Option<(String, usize)> {
    let indent = |line: &str| line.len() - line.trim_start().len();
    let first = lines[start].trim();
    if !first.starts_with("pub fn ") || !first.ends_with('(') || first.contains(['{', ';']) {
        return None;
    }

    let mut joined = first.to_string();
    for (ix, line) in lines.iter().enumerate().skip(start + 1) {
        let code = line.split("//").next().unwrap_or_default().trim();
        if code.is_empty() {
            continue;
        }
        let closes = indent(line) <= indent(lines[start]);
        if closes && code != ") -> Self {" {
            return None;
        }
        if !joined.ends_with('(') {
            joined.push(' ');
        }
        joined.push_str(code);
        if closes {
            return Some((joined, ix));
        }
    }
    None
}

/// Extract the underscore-prefixed parameter that follows a builder's `self` argument.
fn underscore_self_param(signature: &str) -> Option<String> {
    let rest = signature.split_once("(self, ")?.1;
    let end = rest
        .find(|ch: char| ch == ':' || ch == ',' || ch == ')')
        .unwrap_or(rest.len());
    let param = rest[..end].trim();
    param.starts_with('_').then(|| param.to_string())
}

/// Return whether a function body refers to the supplied parameter before its closing brace.
///
/// Whole-line `//` comments are not code, so they are skipped entirely: naming the parameter there
/// is not a use, and a brace quoted there does not move the body's depth. This is the same comment
/// rule the raw-hex scans apply.
fn function_body_uses_param(lines: &[&str], signature_ix: usize, param: &str) -> bool {
    let mut depth = brace_delta(lines[signature_ix]);
    let after_open = lines[signature_ix].split_once('{').map(|(_, body)| body);
    if after_open.is_some_and(|body| contains_identifier(body, param)) {
        return true;
    }

    for line in lines.iter().skip(signature_ix + 1) {
        if line.trim_start().starts_with("//") {
            continue;
        }
        if contains_identifier(line, param) {
            return true;
        }
        depth += brace_delta(line);
        if depth <= 0 {
            return false;
        }
    }

    false
}

/// Return whether `text` mentions `ident` as a whole identifier, so `_id` is not found inside
/// `with_identity`: a match counts only when neither neighbouring character is `_` or ASCII
/// alphanumeric.
fn contains_identifier(text: &str, ident: &str) -> bool {
    let is_ident_char = |ch: char| ch == '_' || ch.is_ascii_alphanumeric();
    text.match_indices(ident).any(|(start, _)| {
        let before = text[..start].chars().next_back();
        let after = text[start + ident.len()..].chars().next();
        !before.is_some_and(is_ident_char) && !after.is_some_and(is_ident_char)
    })
}

/// Return the net curly-brace depth change contributed by one source line.
fn brace_delta(line: &str) -> i32 {
    line.chars().fold(0, |depth, ch| match ch {
        '{' => depth + 1,
        '}' => depth - 1,
        _ => depth,
    })
}

/// Scan sorted Rust files below a root and retain lines accepted by a predicate.
fn scan_files(root: &Path, predicate: impl Fn(&str) -> bool) -> Result<Vec<SourceHit>> {
    let mut hits = Vec::new();
    for entry in WalkDir::new(root).into_iter().filter_entry(|entry| {
        let name = entry.file_name().to_string_lossy();
        name != "target" && name != ".git"
    }) {
        let entry = entry?;
        if !entry.file_type().is_file()
            || entry.path().extension().and_then(|e| e.to_str()) != Some("rs")
        {
            continue;
        }
        let text = read(entry.path())?;
        for (ix, line) in text.lines().enumerate() {
            if predicate(line) {
                hits.push(SourceHit {
                    file: normalize_path(entry.path()),
                    line: ix + 1,
                    text: line.trim().to_string(),
                });
            }
        }
    }
    hits.sort_by(|a, b| (&a.file, a.line).cmp(&(&b.file, b.line)));
    Ok(hits)
}
