//! Semantic contract discovery and validation for component audits.

use std::{
    collections::{BTreeMap, BTreeSet},
    fs,
    path::Path,
};

use anyhow::{Context as _, Result};
use walkdir::WalkDir;

use super::{
    ComponentAuditReport, ComponentClass, ComponentEntry, ContractCheck, ContractSeverity,
    ContractStatus, ContractVerifier, MirrorBaselineFile, REPORT_VERSION, load_component_manifest,
    read,
};

#[cfg(test)]
mod tests;

/// Builds the semantic component checks from the manifest, sources, and registered Rust tests.
///
/// Returns an error when an input cannot be read or parsed.
pub(super) fn contract_checks(root: &Path) -> Result<Vec<ContractCheck>> {
    let components = load_component_manifest(root)?;
    let tests = collect_rust_tests(&root.join("crates/moon-ui-components/src"))?;
    let data_table = read(root.join("crates/moon-ui-components/src/moon/data_table.rs"))?;
    let context_menu = read(root.join("crates/moon-ui-components/src/moon/context_menu.rs"))?;
    let root_source = read(root.join("crates/moon-ui-components/src/root.rs"))?;
    let moon_root_source = read(root.join("crates/moon-ui-components/src/moon/root.rs"))?;
    let facade = read(root.join("crates/moon-ui/src/lib.rs"))?;
    let gallery = read(root.join("crates/moon-ui-gallery/src/main.rs"))?;
    let snapshot_tool = read(root.join("tools/capture-gallery-snapshots.ps1"))?;

    let gallery_missing = public_components_missing_from_gallery(&components, &gallery);
    let visual_missing = missing_visual_baselines(root);
    let mirror_class_drift_issues = mirror_class_drift_issues(root, &components)?;
    let mut checks = vec![
        test_contract(
            "theme_scope.subtree",
            ContractSeverity::Critical,
            &["a_scope_themes_its_child_and_its_popups"],
            &tests,
            "a subtree and its popups must share the local theme without affecting siblings",
        ),
        test_contract(
            "theme_scope.window",
            ContractSeverity::Critical,
            &[
                "windows_with_their_own_configs_keep_palette_rem_and_zoom",
                "installing_an_app_theme_leaves_an_override_in_place",
            ],
            &tests,
            "window overrides must keep their palette, rem size and zoom across app theme changes",
        ),
        test_contract(
            "button.click",
            ContractSeverity::Critical,
            &["test_button_clickable_logic"],
            &tests,
            "button clickability must be covered by a Rust behavior test",
        ),
        test_contract(
            "button.width_api",
            ContractSeverity::Critical,
            &["moon_button_width_builders_preserve_layout_intent"],
            &tests,
            "MoonButton width/full_width builders must preserve layout intent",
        ),
        test_contract(
            "button.solid_variant",
            ContractSeverity::Guardrail,
            &[
                "solid_label_clears_the_contrast_floor_in_every_palette_and_state",
                "solid_label_prefers_on_accent_where_it_is_legible",
                "existing_variants_keep_their_native_mapping",
            ],
            &tests,
            "the solid primary button must keep its label above the contrast floor on every palette and state without changing how existing variants map",
        ),
        pass_if(
            "button.mono_font",
            ContractSeverity::Critical,
            ContractVerifier::VisualGolden,
            visual_missing.is_empty(),
            "MoonButton::mono must affect rendered text font family",
        ),
        test_contract(
            "checkbox.checked_glyph.asset",
            ContractSeverity::Critical,
            &[
                "test_check_icon_stroke_is_rewritten_to_design_width",
                "test_checked_mark_is_sized_and_centred_in_its_box",
            ],
            &tests,
            "checked checkbox must render its check SVG asset at the reviewed size and stroke, centred in the box, not a text glyph",
        ),
        test_contract(
            "checkbox.click_toggles",
            ContractSeverity::Critical,
            &["test_checkbox_handle_click_toggles_and_calls_handler"],
            &tests,
            "checkbox click path must toggle state and call Moon on_change",
        ),
        test_contract(
            "collapsible.click_behavior",
            ContractSeverity::Guardrail,
            &["collapsible_header_click_respects_disabled_and_controlled_state"],
            &tests,
            "collapsible header click must respect disabled and controlled state",
        ),
        test_contract(
            "disclosure.click_behavior",
            ContractSeverity::Guardrail,
            &["disclosure_click_is_inert_without_an_id_or_when_disabled"],
            &tests,
            "a passive disclosure caret must never consume its parent row's click",
        ),
        test_contract(
            "input.utf8_boundary_clamp",
            ContractSeverity::Critical,
            &["test_clamp_to_char_boundary_never_returns_middle_of_utf8_codepoint"],
            &tests,
            "input text slicing must clamp to UTF-8 char boundaries",
        ),
        test_contract(
            "input.tone_accent",
            ContractSeverity::Critical,
            &["test_input_tone_builder_sets_accent_tone"],
            &tests,
            "MoonInput and MoonTextArea tone must affect input selected/focus accent",
        ),
        test_contract(
            "input.mask_contract",
            ContractSeverity::Critical,
            &[
                "test_mask_pattern1",
                "test_mask_pattern2",
                "test_number_input_undo_with_mask",
            ],
            &tests,
            "input mask and number mask behavior must be covered by Rust tests",
        ),
        test_contract(
            "kbd.keystroke_format",
            ContractSeverity::Guardrail,
            &["kbd_formats_keystrokes_like_longbridge"],
            &tests,
            "MoonKbd must preserve Longbridge-style platform keystroke formatting",
        ),
        test_contract(
            "hotkey_input.capture_behavior",
            ContractSeverity::Guardrail,
            &[
                "hotkey_input_does_not_steal_global_shortcuts_when_idle",
                "hotkey_input_waits_for_non_modifier_key",
                "hotkey_input_commits_full_chord_while_recording",
                "hotkey_input_records_a_lone_modifier_on_release",
                "hotkey_input_ignores_a_modifier_that_led_a_chord",
                "hotkey_input_records_capslock_from_its_state_flip",
                "hotkey_input_modifier_watch_is_silent_while_idle",
                "a_state_snapshot_after_losing_focus_is_not_a_press",
            ],
            &tests,
            "MoonHotkeyInput must record complete shortcuts, including the keys that arrive as modifier changes, without stealing idle app keybindings",
        ),
        test_contract(
            "rating.click_behavior",
            ContractSeverity::Guardrail,
            &[
                "rating_value_and_max_are_clamped",
                "rating_click_value_respects_disabled_and_range",
            ],
            &tests,
            "rating value/click handling must clamp and ignore disabled clicks",
        ),
        test_contract(
            "radio.click_behavior",
            ContractSeverity::Guardrail,
            &["radio_click_value_respects_disabled_state"],
            &tests,
            "radio click handling must select true and ignore disabled clicks",
        ),
        test_contract(
            "status_bar.click_behavior",
            ContractSeverity::Guardrail,
            &["interactive_text_item_dispatches_click_without_external_hitbox"],
            &tests,
            "status-bar text actions must dispatch from their rendered bounds while static labels and separators remain inert",
        ),
        pass_if(
            "data_table.text_clipping",
            ContractSeverity::Critical,
            ContractVerifier::VisualGolden,
            visual_missing.is_empty(),
            "data table cells must clip text inside their column",
        ),
        pass_if(
            "data_table.scroll_axis",
            ContractSeverity::Critical,
            ContractVerifier::StructuralSource,
            data_table.contains("restrict_scroll_to_axis"),
            "data table x-scroll layer must opt into GPUI axis restriction; GPUI scroll behavior is covered by scroll tests",
        ),
        pass_if(
            "context_menu.root_owned",
            ContractSeverity::Guardrail,
            ContractVerifier::StructuralSource,
            context_menu.contains("open_context_menu")
                || context_menu.contains("MoonContextMenuOverlay"),
            "context menu must be rooted in Moon overlay/window ownership",
        ),
        test_contract(
            "context_menu.edge_clamp",
            ContractSeverity::Guardrail,
            &[
                "context_menu_origin_clamps_to_viewport_edges",
                "context_menu_requested_max_height_limits_vertical_clamp",
                "fitted_root_context_menu_grows_and_stays_inside_scaled_viewports",
                "fitted_root_context_menu_dismisses_once_per_escape_or_outside_click",
            ],
            &tests,
            "context menu origin must clamp fitted width and height to the viewport while the Root-owned route preserves one-shot dismissal",
        ),
        test_contract(
            "dropdown.select_behavior",
            ContractSeverity::Guardrail,
            &[
                "menu_item_clickability_respects_kind_and_disabled_state",
                "rendered_action_label_dispatches_while_static_label_stays_inert",
                "dropdown_select_plan_respects_close_and_controlled_state",
            ],
            &tests,
            "dropdown/menu selection must accept enabled item and action-label rows, ignore disabled/static rows, and close only when configured",
        ),
        test_contract(
            "dropdown.menu_placement",
            ContractSeverity::Guardrail,
            &[
                "open_menu_hangs_just_below_its_trigger",
                "supplied_bounds_menu_also_hangs_just_below_its_trigger",
            ],
            &tests,
            "an open dropdown menu must hug its trigger's bottom edge on both the in-flow and the caller-supplied-bounds path; the gallery snapshots render popups closed and cannot see this",
        ),
        test_contract(
            "dropdown.fitted_width",
            ContractSeverity::Guardrail,
            &[
                "fitted_trigger_preserves_caret_at_independent_scale_extremes",
                "scaled_trigger_uses_font_width_without_clipping_component_chrome",
                "fitted_dropdown_stays_inside_both_viewport_edges_at_independent_scales",
            ],
            &tests,
            "fitted and scaled dropdowns must preserve trigger chrome and keep their open menus inside the viewport across independent UI and font scales",
        ),
        test_contract(
            "popup_menu.fitted_width",
            ContractSeverity::Guardrail,
            &[
                "fitted_menu_accounts_for_right_label_and_its_gap",
                "fitted_submenu_resolves_width_from_its_own_items",
                "scaled_menu_width_retains_fitted_rows_at_independent_scale_extremes",
                "menu_max_height_distinguishes_ui_scaled_and_rendered_values",
                "palette_only_menu_render_rejects_measured_width_policies",
            ],
            &tests,
            "fitted and scaled popup menus must reserve scaled row chrome, trailing-label geometry, maximum height, and per-level submenu sizing",
        ),
        test_contract(
            "dock.behavior_contracts",
            ContractSeverity::Guardrail,
            &[
                "moon_dock_panel_builder_flags_are_observable",
                "dock_item_add_panel_creates_tabs_and_activates_new_panel",
                "dock_clamps_tile_meta_inside_root_bounds",
                "move_panel_to_tabs_resolves_target_after_take",
                "move_panel_to_tabs_ignores_self_drop_before_take",
            ],
            &tests,
            "dock must preserve panel flags, tab creation, tab-move target resolution, self-drop guards, tile clamping, and cached panel embedding",
        ),
        test_contract(
            "tree.strategy_tree_capabilities",
            ContractSeverity::Guardrail,
            &[
                "empty_folder_is_visible_and_expandable_by_explicit_flag",
                "selected_ids_survive_rebuild_by_id",
                "force_expanded_does_not_mutate_expanded_ids",
                "multi_selection_supports_shift_range_and_secondary_toggle",
                "tree_typed_dnd_builders_are_composable",
            ],
            &tests,
            "tree must preserve strategy-tree requirements: empty folders, id-based state, temporary force-open search state, multi-selection, and typed row DnD hooks",
        ),
        pass_if(
            "legacy_dock.internal_only",
            ContractSeverity::Guardrail,
            ContractVerifier::StructuralSource,
            components.iter().any(|component| {
                component.concept == "longbridge_dock_legacy"
                    && component.class == ComponentClass::Internal
                    && component.public_path.is_none()
                    && component
                        .upstream_ref
                        .as_deref()
                        .is_some_and(|upstream_ref| upstream_ref.starts_with("Longbridge::dock"))
            }) && !facade.contains("pub mod components")
                && !facade.contains("dock::"),
            "legacy Longbridge dock must stay manifest-owned as Internal and must not be exported through the public moon_ui facade",
        ),
        issue_list_check(
            "mirror.class_matches_donor_drift",
            ContractVerifier::StructuralSource,
            &mirror_class_drift_issues,
            "Mirror components have zero donor drift; TrackedFork components have reviewed donor drift within manifest budget",
            "component class and donor drift are inconsistent",
            "; ",
        ),
        pass_if(
            "root.moon_owned_type",
            ContractSeverity::Guardrail,
            ContractVerifier::StructuralSource,
            root_source.contains("pub struct MoonRoot")
                && root_source.contains("pub type Root = MoonRoot")
                && !moon_root_source.contains("pub type MoonRoot = crate::Root"),
            "MoonRoot must be the real root type; Root may remain only as a compatibility alias",
        ),
        test_contract(
            "popover.open_close_lifecycle",
            ContractSeverity::Guardrail,
            &["test_popover_builder_chaining"],
            &tests,
            "popover open/close builder lifecycle must stay covered by Rust tests",
        ),
        test_contract(
            "popover.content_width",
            ContractSeverity::Guardrail,
            &[
                "content_width_policies_reserve_scaled_popup_chrome",
                "intrinsic_popover_shrink_wraps_its_rendered_child",
            ],
            &tests,
            "popover content-width policies must add component-owned chrome and intrinsic popovers must shrink-wrap rendered content",
        ),
        test_contract(
            "segmented_control.fitted_interaction",
            ContractSeverity::Guardrail,
            &[
                "fitted_item_preserves_the_boundary_and_ellipsizes_one_past_it",
                "disabled_and_replaced_cells_expose_no_native_interactions",
                "replaced_cell_releases_its_full_width_to_the_inline_editor",
                "rendered_cells_preserve_width_and_gate_native_interactions",
                "fitted_segment_width_survives_high_ui_low_font_render",
            ],
            &tests,
            "fitted segmented cells must keep viable pre-render widths, reserve replacement width for inline content, and gate rendered native interactions",
        ),
        test_contract(
            "segmented_control.filled_selection",
            ContractSeverity::Guardrail,
            &[
                "a_new_control_keeps_the_underline_selection",
                "filled_label_clears_the_contrast_floor_on_its_fill_in_both_themes",
                "only_a_gapless_filled_strip_joins_into_one_outline",
                "joined_filled_cells_abut_and_keep_their_widths",
            ],
            &tests,
            "segmented controls must default to the underline selection, keep filled labels legible on their fill, and join gapless filled items without widening them",
        ),
        test_contract(
            "tag.variants",
            ContractSeverity::Guardrail,
            &[
                "default_tag_keeps_the_original_outline_pill",
                "soft_and_filled_labels_clear_the_contrast_floor",
                "soft_and_filled_paint_their_fill_not_a_border",
                "small_radius_and_compact_geometry_match_the_status_chip",
            ],
            &tests,
            "tags must keep the outline pill by default, and soft or filled tags must keep their labels above the contrast floor on both palettes",
        ),
        test_contract(
            "tag.severity_chip",
            ContractSeverity::Guardrail,
            &[
                "tinted_chip_label_and_count_clear_the_contrast_floor",
                "neutral_tinted_chip_stays_plain",
                "severity_count_goes_neutral_and_dimmed_only_at_zero",
                "a_new_tag_has_no_count_click_or_selection",
                "clickable_tag_dispatches_its_click",
                "dimmed_label_stays_above_the_contrast_floor",
            ],
            &tests,
            "tinted severity chips must keep label and count above the contrast floor, go neutral and dimmed at zero, stay inert by default, and dispatch their click",
        ),
        test_contract(
            "color_picker.trigger_style",
            ContractSeverity::Guardrail,
            &[
                "default_trigger_keeps_the_original_field",
                "swatch_trigger_is_a_frameless_mockup_sized_swatch",
                "swatch_trigger_follows_the_ui_scale",
            ],
            &tests,
            "colour pickers must keep the 128px field trigger by default, and the swatch trigger must be a frameless scaled swatch with an optional hex label",
        ),
        test_contract(
            "number_input.value_room",
            ContractSeverity::Guardrail,
            &[
                "the_widest_value_is_the_longest_range_end_or_six_open_digits",
                "the_width_floor_adds_buttons_padding_value_and_unit",
                "a_content_sized_number_input_keeps_room_for_its_value",
            ],
            &tests,
            "number inputs must keep room for their widest value and unit between the buttons, even in a content-sized row",
        ),
        test_contract(
            "segmented_control.density",
            ContractSeverity::Guardrail,
            &[
                "regular_density_keeps_the_original_cell_chrome",
                "compact_density_tightens_padding_and_drops_an_empty_hotkey_gap",
                "compact_cells_fit_narrower_and_render_at_their_fitted_width",
            ],
            &tests,
            "segmented controls must keep the regular cell geometry by default, and a compact control must fit and render narrower cells at their fitted width",
        ),
        test_contract(
            "segmented_control.count_pill",
            ContractSeverity::Guardrail,
            &[
                "count_pill_label_clears_the_contrast_floor_in_both_themes",
                "counted_item_reserves_its_pill_and_renders_it_inside_the_cell",
            ],
            &tests,
            "segment count pills must keep their digits above the contrast floor in every tone on both palettes, and a fitted cell must reserve and contain its pill",
        ),
        test_contract(
            "select.open_select_lifecycle",
            ContractSeverity::Guardrail,
            &[
                "test_select_initial_selection_seeds_cursor",
                "test_select_initial_grouped_selection_seeds_cursor",
            ],
            &tests,
            "select open/select lifecycle must keep initial selection and cursor state covered",
        ),
        test_contract(
            "skeleton.longbridge_capabilities",
            ContractSeverity::Guardrail,
            &["skeleton_keeps_longbridge_secondary_and_animation_controls"],
            &tests,
            "MoonSkeleton must preserve secondary and animation controls from Longbridge while keeping Moon styling",
        ),
        pass_if(
            "slider.diffused_visual_state",
            ContractSeverity::Critical,
            ContractVerifier::VisualGolden,
            visual_missing.is_empty(),
            "MoonSlider diffused visual state must be covered by committed gallery golden snapshots",
        ),
        test_contract(
            "date_time_picker.time_behavior",
            ContractSeverity::Guardrail,
            &[
                "picking_a_day_keeps_the_popup_open_for_the_time_drums",
                "spinning_the_time_keeps_the_day",
                "the_drums_wrap_without_disturbing_the_day",
                "clearing_resets_both_halves_of_the_value",
            ],
            &tests,
            "picking a day must keep the popup open for the time drums, spinning the clock must keep the day and never roll it, and clearing must reset both halves",
        ),
        test_contract(
            "time_picker.wheel_behavior",
            ContractSeverity::Guardrail,
            &[
                "a_drum_wraps_in_both_directions",
                "scrolling_up_walks_the_drum_backwards",
                "one_wheel_notch_moves_exactly_one_row",
                "one_wheel_notch_changes_exactly_one_minute",
                "sub_row_movement_accumulates_instead_of_vanishing",
                "the_minute_drum_walks_whole_steps",
                "the_value_reads_back_as_zero_padded_hh_mm",
            ],
            &tests,
            "time drums must wrap in both directions, follow the platform scroll direction, move exactly one value per wheel notch regardless of the system lines-per-scroll setting, accumulate sub-row trackpad movement, walk whole minute steps, and read back as zero-padded hh:mm",
        ),
        test_contract(
            "number_input.step_behavior",
            ContractSeverity::Guardrail,
            &[
                "up_and_down_keys_step_and_clamp_to_the_range",
                "partial_and_empty_entries_have_no_value",
                "seed_values_clamp_into_the_range",
            ],
            &tests,
            "number inputs must step by the configured step on Up/Down, clamp to min/max, and never read a half-typed entry as a value",
        ),
        test_contract(
            "stacked_bar.proportions",
            ContractSeverity::Guardrail,
            &[
                "a_larger_total_leaves_the_rest_of_the_track_empty",
                "overflowing_segments_are_scaled_to_fit_the_bar",
                "unusable_amounts_draw_nothing",
                "rendered_segments_take_their_share_of_the_track",
            ],
            &tests,
            "stacked bars must draw each segment at its share of the larger of total and sum, ignore unusable amounts, and never spill past the track",
        ),
        test_contract(
            "selectable_card.selection_behavior",
            ContractSeverity::Guardrail,
            &[
                "only_the_selected_card_takes_the_accent_border",
                "cards_select_by_click_and_keyboard_but_not_when_disabled",
            ],
            &tests,
            "selectable cards must show an accent border only when selected, select by click and by Space on the focused card, and ignore a disabled card",
        ),
        test_contract(
            "stepper.value_behavior",
            ContractSeverity::Guardrail,
            &["stepper_next_value_clamps_to_range_and_positive_step"],
            &tests,
            "stepper value changes must clamp to min/max and normalize non-positive steps",
        ),
        test_contract(
            "steps.state_layout",
            ContractSeverity::Guardrail,
            &[
                "steps_before_the_current_one_are_done_and_after_it_pending",
                "only_done_markers_are_filled_and_pending_steps_lose_the_accent",
                "a_narrow_row_wraps_and_a_wide_one_stays_on_one_line",
                "vertical_steps_stack_one_below_another",
            ],
            &tests,
            "step indicators must derive done/current/pending from the current index, keep the states visually distinct, and wrap or stack instead of squeezing",
        ),
        test_contract(
            "toggle.click_behavior",
            ContractSeverity::Guardrail,
            &["toggle_click_plan_respects_disabled_and_controlled_state"],
            &tests,
            "toggle click handling must respect disabled and controlled state",
        ),
        test_contract(
            "virtual_list.visible_range_reporting",
            ContractSeverity::Guardrail,
            &[
                "visible_range_observer_never_sees_the_measured_row",
                "flipped_list_reports_the_range_it_renders",
                "scrolled_list_reports_the_rows_under_the_offset",
                "emptied_list_still_reports_its_empty_range",
                "collapsed_list_reports_nothing_at_all",
                "padded_list_still_reports_the_row_it_draws",
            ],
            &tests,
            "the virtual list must report only ranges it renders, never the row it measured, and must still report once it holds no rows",
        ),
        pass_if(
            "window_frame.visual_types",
            ContractSeverity::Critical,
            ContractVerifier::VisualGolden,
            visual_missing.is_empty(),
            "MoonWindowFrame visual chrome types must be covered by committed gallery golden snapshots",
        ),
        pass_if(
            "visual_snapshots",
            ContractSeverity::Guardrail,
            ContractVerifier::VisualGolden,
            gallery.contains("--snapshot-dir")
                && gallery.contains("--theme")
                && gallery.contains("snapshot_name")
                && snapshot_tool.contains("$Themes = @(\"Dark\", \"Light\")")
                && gallery.contains("snapshot_window_image(")
                && gallery.contains("clear_snapshot_dir")
                && snapshot_tool.contains("cargo run -p moon-ui-gallery --features snapshot")
                && snapshot_tool.contains("Compare-Png")
                && snapshot_tool.contains("elseif ($Compare)")
                && visual_missing.is_empty(),
            if visual_missing.is_empty() {
                "gallery must own page switching, light/dark theme switching, committed golden PNGs, and visual diff comparison"
            } else {
                "gallery visual golden snapshot(s) are missing"
            },
        ),
        issue_list_check(
            "gallery.manifest_coverage",
            ContractVerifier::StructuralSource,
            &gallery_missing,
            "gallery coverage must include every public manifest component",
            "gallery coverage is missing public manifest component(s)",
            ", ",
        ),
        issue_list_check(
            "gallery.visual_coverage",
            ContractVerifier::VisualGolden,
            &visual_missing,
            "gallery dark/light golden snapshots must be committed for every gallery page",
            "missing committed gallery golden snapshot(s)",
            ", ",
        ),
    ];
    let produced_contracts = checks
        .iter()
        .map(|check| check.id.as_str())
        .collect::<BTreeSet<_>>();
    let manifest_contracts = components
        .iter()
        .flat_map(|component| component.contracts.iter().map(String::as_str))
        .collect::<BTreeSet<_>>();
    let missing_contract_checks = manifest_contracts
        .difference(&produced_contracts)
        .map(|id| (*id).to_string())
        .collect::<Vec<_>>();
    checks.push(issue_list_check(
        "manifest.contracts_have_verifiers",
        ContractVerifier::StructuralSource,
        &missing_contract_checks,
        "every contract named by the component manifest has an audit verifier",
        "manifest contract(s) without audit verifier",
        ", ",
    ));
    checks.sort_by(|a, b| a.id.cmp(&b.id));
    Ok(checks)
}

/// Return donor drift issues for mirror and tracked-fork components.
fn mirror_class_drift_issues(root: &Path, components: &[ComponentEntry]) -> Result<Vec<String>> {
    let baseline = load_mirror_baseline(root)?;
    let manifest = components
        .iter()
        .map(|component| (component.concept.as_str(), component))
        .collect::<BTreeMap<_, _>>();
    let mut problems = Vec::new();

    if baseline.version != REPORT_VERSION {
        problems.push(format!(
            "mirror baseline version {} != audit version {}",
            baseline.version, REPORT_VERSION
        ));
    }
    if !baseline.donor_root_provided {
        problems.push("mirror baseline was recorded without donor_root".to_string());
    }

    for entry in baseline.entries {
        let changed_files = entry.donor_changed_files.unwrap_or_default();
        let Some(component) = manifest.get(entry.concept.as_str()) else {
            problems.push(format!(
                "{} appears in mirror baseline but not in component manifest",
                entry.concept
            ));
            continue;
        };

        match component.class {
            ComponentClass::Mirror => {
                if !changed_files.is_empty() {
                    problems.push(format!(
                        "{} is Mirror but has {} donor-changed file(s): {}",
                        entry.concept,
                        changed_files.len(),
                        changed_files.join(", ")
                    ));
                }
            }
            ComponentClass::TrackedFork => {
                if changed_files.is_empty() {
                    problems.push(format!(
                        "{} is TrackedFork but currently has no donor drift",
                        entry.concept
                    ));
                    continue;
                }
                let budget = component.donor_drift_budget.unwrap_or(0);
                if changed_files.len() > budget {
                    problems.push(format!(
                        "{} donor drift exceeds budget: {} > {} ({})",
                        entry.concept,
                        changed_files.len(),
                        budget,
                        changed_files.join(", ")
                    ));
                }
                if component
                    .fork_reason
                    .as_deref()
                    .is_none_or(|reason| reason.trim().is_empty())
                {
                    problems.push(format!(
                        "{} is TrackedFork without fork_reason",
                        entry.concept
                    ));
                }
            }
            _ => {
                if !changed_files.is_empty() {
                    problems.push(format!(
                        "{} appears in mirror baseline with donor drift but manifest class is {:?}",
                        entry.concept, component.class
                    ));
                }
            }
        }
    }

    Ok(problems)
}

/// Load the pinned donor-mirror baseline from the workspace documentation.
fn load_mirror_baseline(root: &Path) -> Result<MirrorBaselineFile> {
    let path = root.join("docs/component-mirror-baseline.json");
    let text = fs::read_to_string(&path).with_context(|| format!("read {}", path.display()))?;
    serde_json::from_str(&text).with_context(|| format!("parse {}", path.display()))
}

/// Return public manifest components that have no gallery coverage entry.
fn public_components_missing_from_gallery(
    components: &[ComponentEntry],
    gallery: &str,
) -> Vec<String> {
    let mut missing = Vec::new();
    for component in components {
        let Some(public_path) = &component.public_path else {
            continue;
        };
        let public_name = public_path.rsplit("::").next().unwrap_or(public_path);
        if !gallery.contains(&format!("\"{public_name}\"")) {
            missing.push(format!("{} ({public_path})", component.concept));
        }
    }
    missing
}

/// Indexed metadata for one discovered Rust test function.
#[derive(Debug)]
struct RustTest {
    file: String,
    line: usize,
    ignored: bool,
}

/// Lookup tables for enabled and ignored Rust tests discovered in component sources.
#[derive(Debug)]
struct TestIndex {
    tests: BTreeMap<String, RustTest>,
}

/// Index named Rust tests under the supplied component source root.
///
/// An attribute wrapped over several lines is read as one attribute.
fn collect_rust_tests(src_root: &Path) -> Result<TestIndex> {
    let mut tests = BTreeMap::new();
    for entry in WalkDir::new(src_root).sort_by_file_name() {
        let entry = entry.with_context(|| format!("walk {}", src_root.display()))?;
        if !entry.file_type().is_file() || entry.path().extension().is_none_or(|ext| ext != "rs") {
            continue;
        }

        let rel = entry
            .path()
            .strip_prefix(src_root)
            .with_context(|| {
                format!(
                    "strip {} from {}",
                    src_root.display(),
                    entry.path().display()
                )
            })?
            .to_string_lossy()
            .replace('\\', "/");
        let text = read(entry.path().to_path_buf())?;
        let mut attrs = Vec::<String>::new();
        let lines = text.lines().map(str::trim).collect::<Vec<_>>();
        let mut next = 0;
        while let Some(&trimmed) = lines.get(next) {
            let ix = next;
            if trimmed.starts_with("#[") {
                next += attribute_line_count(&lines[ix..]);
                attrs.push(lines[ix..next].concat());
                continue;
            }
            next += 1;
            if let Some(name) = parse_rust_fn_name(trimmed) {
                let is_test = attrs.iter().any(|attr| {
                    attr == "#[test]"
                        || attr == "#[gpui::test]"
                        || attr.starts_with("#[gpui::test(")
                });
                if is_test {
                    tests.insert(
                        name.to_string(),
                        RustTest {
                            file: rel.clone(),
                            line: ix + 1,
                            ignored: attrs.iter().any(|attr| attr.starts_with("#[ignore")),
                        },
                    );
                }
            }
            if !trimmed.is_empty() && !trimmed.starts_with("//") {
                attrs.clear();
            }
        }
    }
    Ok(TestIndex { tests })
}

/// Count the lines taken by the attribute that opens on the first of `lines`.
///
/// Brackets inside string literals, character literals and comments do not count. Returns 1 when
/// the attribute never closes, so malformed text cannot hide the lines after it.
fn attribute_line_count(lines: &[&str]) -> usize {
    let mut depth = 0usize;
    // Block comments nest in Rust, so an inner `*/` does not end the outer one.
    let mut comment_depth = 0usize;
    // The closing delimiter of the string literal being read, and whether it honours `\` escapes.
    let mut string: Option<(String, bool)> = None;
    for (ix, line) in lines.iter().enumerate() {
        let mut rest = *line;
        while let Some(c) = rest.chars().next() {
            let mut tail = rest[c.len_utf8()..].chars();
            if let Some((end, escapes)) = &string {
                if *escapes && c == '\\' {
                    tail.next();
                    rest = tail.as_str();
                } else if let Some(after) = rest.strip_prefix(end.as_str()) {
                    rest = after;
                    string = None;
                } else {
                    rest = tail.as_str();
                }
                continue;
            }
            if let Some(after) = rest.strip_prefix("/*") {
                comment_depth += 1;
                rest = after;
                continue;
            }
            if comment_depth > 0 {
                if let Some(after) = rest.strip_prefix("*/") {
                    comment_depth -= 1;
                    rest = after;
                } else {
                    rest = tail.as_str();
                }
                continue;
            }
            if rest.starts_with("//") {
                break;
            }
            match c {
                '"' => string = Some(("\"".to_string(), true)),
                'r' => {
                    let unhashed = tail.as_str().trim_start_matches('#');
                    if let Some(body) = unhashed.strip_prefix('"') {
                        let hashes = tail.as_str().len() - unhashed.len();
                        string = Some((format!("\"{}", "#".repeat(hashes)), false));
                        tail = body.chars();
                    }
                }
                '\'' => {
                    let mut literal = tail.clone();
                    if literal.next() == Some('\\') {
                        literal.next();
                    }
                    if literal.next() == Some('\'') {
                        tail = literal;
                    }
                }
                '[' => depth += 1,
                ']' => {
                    depth = depth.saturating_sub(1);
                    if depth == 0 {
                        return ix + 1;
                    }
                }
                _ => {}
            }
            rest = tail.as_str();
        }
    }
    1
}

/// Parse a bare Rust function name from a trimmed function declaration.
fn parse_rust_fn_name(trimmed: &str) -> Option<&str> {
    let rest = trimmed
        .strip_prefix("fn ")
        .or_else(|| trimmed.strip_prefix("async fn "))?;
    let name = rest
        .split(|c: char| !(c == '_' || c.is_ascii_alphanumeric()))
        .next()?;
    (!name.is_empty()).then_some(name)
}

/// Evaluate a behavioral-test contract against the discovered test index.
fn test_contract(
    id: &str,
    severity: ContractSeverity,
    required_tests: &[&str],
    tests: &TestIndex,
    details: &str,
) -> ContractCheck {
    let missing = required_tests
        .iter()
        .filter(|name| !tests.tests.contains_key(**name))
        .copied()
        .collect::<Vec<_>>();
    let ignored = required_tests
        .iter()
        .filter_map(|name| {
            tests
                .tests
                .get(*name)
                .filter(|test| test.ignored)
                .map(|test| format!("{} ({}:{})", name, test.file, test.line))
        })
        .collect::<Vec<_>>();

    let status = if missing.is_empty() && ignored.is_empty() {
        ContractStatus::Pass
    } else {
        ContractStatus::Fail
    };
    let details = if status == ContractStatus::Pass {
        format!(
            "{}; covered by Rust test(s): {}",
            details,
            required_tests.join(", ")
        )
    } else {
        let mut problems = Vec::new();
        if !missing.is_empty() {
            problems.push(format!("missing test(s): {}", missing.join(", ")));
        }
        if !ignored.is_empty() {
            problems.push(format!("ignored test(s): {}", ignored.join(", ")));
        }
        format!("{}; {}", details, problems.join("; "))
    };

    ContractCheck {
        id: id.to_string(),
        status,
        severity,
        verifier: ContractVerifier::BehavioralTest,
        details,
    }
}

/// Return missing dark/light visual baselines for gallery pages that require them.
fn missing_visual_baselines(root: &Path) -> Vec<String> {
    const THEMES: &[&str] = &["Dark", "Light"];
    const PAGES: &[&str] = &[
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

    let baseline_root = root.join("crates/moon-ui-gallery/snapshots/baseline");
    let mut missing = Vec::new();
    for theme in THEMES {
        for page in PAGES {
            let name = format!("{theme}-{page}.png");
            if !baseline_root.join(&name).is_file() {
                missing.push(name);
            }
        }
    }
    missing
}

/// Build a contract result whose status reflects the supplied condition.
fn pass_if(
    id: &str,
    severity: ContractSeverity,
    verifier: ContractVerifier,
    condition: bool,
    details: &str,
) -> ContractCheck {
    ContractCheck {
        id: id.to_string(),
        status: if condition {
            ContractStatus::Pass
        } else {
            ContractStatus::Fail
        },
        severity,
        verifier,
        details: details.to_string(),
    }
}

/// Build a critical contract result from a list of found issues.
///
/// Passes with `pass_details` when `issues` is empty; otherwise fails with `fail_prefix`, a colon
/// and every issue in order joined by `separator`.
fn issue_list_check(
    id: &str,
    verifier: ContractVerifier,
    issues: &[String],
    pass_details: &str,
    fail_prefix: &str,
    separator: &str,
) -> ContractCheck {
    let (status, details) = if issues.is_empty() {
        (ContractStatus::Pass, pass_details.to_string())
    } else {
        (
            ContractStatus::Fail,
            format!("{fail_prefix}: {}", issues.join(separator)),
        )
    };
    ContractCheck {
        id: id.to_string(),
        status,
        severity: ContractSeverity::Critical,
        verifier,
        details,
    }
}

/// Return human-readable failures for every non-passing critical contract.
pub(super) fn check_critical_contracts(report: &ComponentAuditReport) -> Vec<String> {
    report
        .contracts
        .iter()
        .filter(|contract| {
            contract.severity == ContractSeverity::Critical
                && contract.status != ContractStatus::Pass
        })
        .map(|contract| {
            format!(
                "critical contract {} is {:?}: {}",
                contract.id, contract.status, contract.details
            )
        })
        .collect()
}
