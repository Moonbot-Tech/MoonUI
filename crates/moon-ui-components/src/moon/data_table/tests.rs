//! Regression coverage for data-table sizing, scrolling and overlay ownership.

// Do not use `super::*`: the glob would import the `gpui::test` macro, causing `#[test]` to
// recursively expand into itself.
use super::{
    MIN_COLUMN_WIDTH, MoonDataCell, MoonDataRow, MoonDataTable, MoonDataTableColumn,
    MoonDataTableState, MoonDataTableWidthPolicy, is_select_all_shortcut,
};
use crate::moon::{
    MOON_SCROLLBAR_TRACK, MoonPalette, MoonRect, MoonScrollbarVisibility, MoonTheme,
};
use gpui::{AppContext as _, Modifiers, MouseButton, VisualTestContext, div, point, px};
use std::time::Duration;
use std::{cell::RefCell, rc::Rc};

/// Build a test column with matching key and label.
fn col(key: &str, width: f32) -> MoonDataTableColumn {
    MoonDataTableColumn::new(key.to_string(), key.to_string(), width)
}

/// Collect computed widths for concise layout assertions.
fn widths(columns: &[MoonDataTableColumn]) -> Vec<f32> {
    columns.iter().map(|c| c.width).collect()
}

/// Exercise layout at unit scale without a gutter and return the render copies.
fn layout(
    mut columns: Vec<MoonDataTableColumn>,
    available: f32,
    policy: MoonDataTableWidthPolicy,
) -> Vec<MoonDataTableColumn> {
    super::column_layout::auto_width_columns(&mut columns, available, policy, f32::round);
    columns
}

/// Catches excluding every saved column from growth and leaving a gap after a window resize.
#[test]
fn saved_widths_fill_only_the_visible_viewport_without_changing_preferences() {
    let mut state = MoonDataTableState::new();
    for (key, width) in [("a", 380.0), ("b", 760.0), ("c", 380.0), ("hidden", 500.0)] {
        state.set_column_width(key, width);
    }
    let saved = state.column_widths.clone();
    for policy in [
        MoonDataTableWidthPolicy::Preserve,
        MoonDataTableWidthPolicy::Fit,
    ] {
        let render = |viewport, columns| {
            widths(&layout(
                MoonDataTable::ordered_columns(columns, &state),
                viewport,
                policy,
            ))
        };
        let visible = || vec![col("a", 50.0), col("b", 50.0), col("c", 50.0)];
        assert_eq!(render(1640.0, visible()), [410.0, 820.0, 410.0]);
        let narrow = match policy {
            MoonDataTableWidthPolicy::Preserve => [380.0, 760.0, 380.0],
            MoonDataTableWidthPolicy::Fit => [300.0, 600.0, 300.0],
        };
        assert_eq!(render(1200.0, visible()), narrow);
        assert_eq!(render(1640.0, visible()), [410.0, 820.0, 410.0]);
        let mut columns = visible();
        columns[2].no_grow = true;
        assert_eq!(render(1640.0, columns), [420.0, 840.0, 380.0]);
        assert_eq!(render(1640.0, vec![col("c", 50.0).no_grow()]), [380.0]);
    }
    assert_eq!(state.column_widths, saved);
}

/// Catches treating a saved filler like an ordinary weight or letting a hidden filler
/// prevent the remaining columns from reaching the edge.
#[test]
fn saved_fillers_share_only_after_untouched_columns() {
    let mut state = MoonDataTableState::new();
    for (key, width) in [("a", 100.0), ("b", 200.0), ("c", 300.0)] {
        state.set_column_width(key, width);
    }
    let saved = state.column_widths.clone();
    for policy in [
        MoonDataTableWidthPolicy::Fit,
        MoonDataTableWidthPolicy::Preserve,
    ] {
        let render = |columns| {
            widths(&layout(
                MoonDataTable::ordered_columns(columns, &state),
                1000.0,
                policy,
            ))
        };
        let a = col("a", 50.0);
        let b = col("b", 50.0);
        let c = col("c", 50.0).fill();
        assert_eq!(
            render(vec![a.clone(), b.clone(), c.clone()]),
            [100.0, 200.0, 700.0]
        );
        assert_eq!(render(vec![a.clone(), b.clone()]), [333.0, 667.0]);
        assert_eq!(
            render(vec![a.clone().fill(), b, c.clone()]),
            [200.0, 200.0, 600.0]
        );
        assert_eq!(render(vec![a, col("new", 80.0), c]), [100.0, 600.0, 300.0]);
    }
    assert_eq!(state.column_widths, saved);
}

/// Catches accumulating rounding error across many equal saved widths, or enlarging
/// those widths when a single visible column still has its automatic size.
#[test]
fn ten_columns_close_the_last_pixel_and_prefer_an_untouched_column() {
    let mut state = MoonDataTableState::new();
    let columns = (0..10)
        .map(|i| col(&i.to_string(), 100.0))
        .collect::<Vec<_>>();
    for i in 0..9 {
        state.set_column_width(i.to_string(), 150.0);
    }
    let render = |state: &MoonDataTableState| {
        widths(&layout(
            MoonDataTable::ordered_columns(columns.clone(), state),
            1504.0,
            MoonDataTableWidthPolicy::Preserve,
        ))
    };
    let mut expected = vec![150.0; 9];
    expected.push(154.0);
    assert_eq!(render(&state), expected);
    state.set_column_width("9", 150.0);
    let filled = render(&state);
    assert_eq!(filled.iter().sum::<f32>(), 1504.0);
    assert!(filled.iter().all(|w| (150.0..=151.0).contains(w)));
}

/// Catches a negative untouched width when saved columns round up on another display.
#[test]
fn rounding_saved_widths_cannot_consume_the_untouched_column() {
    let mut fixed = col("fixed", 100.8);
    fixed.user_sized = true;
    let mut columns = vec![fixed; 20];
    columns.push(col("last", 2.0));
    let rendered = layout(columns, 2019.0, MoonDataTableWidthPolicy::Preserve);
    assert_eq!(rendered[20].width, 2.0);
}

/// Catches a first drag inheriting several columns' worth of independent Fit rounding.
#[test]
fn fit_closes_the_device_pixel_gap_before_a_press() {
    let rendered = layout(
        vec![col("a", 110.0); 10],
        1004.0,
        MoonDataTableWidthPolicy::Fit,
    );
    assert_eq!(
        rendered.iter().map(|c| c.width.round()).sum::<f32>(),
        1004.0
    );
}

/// Catches growing saved columns while an untouched column can still take all the space.
#[test]
fn auto_width_upscale_path_unchanged() {
    // In a wide viewport, untouched columns stretch while a user-sized column keeps its width.
    let mut fixed = col("a", 100.0);
    fixed.user_sized = true;
    let out = layout(
        vec![fixed, col("b", 100.0)],
        500.0,
        MoonDataTableWidthPolicy::Fit,
    );
    assert_eq!(widths(&out), vec![100.0, 400.0]);
}

/// Catches skipping narrow-viewport scaling in
/// `column_layout::auto_width_columns`, which would hide columns beyond the visible
/// table width.
#[test]
fn auto_width_downscale_fits_narrow_viewport() {
    // In a narrow viewport, widths shrink to the available total without disappearing.
    let out = layout(
        vec![col("a", 200.0), col("b", 200.0), col("c", 200.0)],
        300.0,
        MoonDataTableWidthPolicy::Fit,
    );
    let sum: f32 = widths(&out).iter().sum();
    assert!((sum - 300.0).abs() < 0.5, "sum={sum}");
    assert!(out.iter().all(|c| c.width >= MIN_COLUMN_WIDTH));
}

/// Catches removing the minimum-width water fill from
/// `column_layout::auto_width_columns`, which would collapse small columns below
/// their usable width.
#[test]
fn auto_width_downscale_respects_min_floor_water_fill() {
    // With 500 + 50 in 400 pixels, b pins at 40 and a takes the remainder.
    let out = layout(
        vec![col("a", 500.0), col("b", 50.0)],
        400.0,
        MoonDataTableWidthPolicy::Fit,
    );
    assert_eq!(widths(&out), vec![360.0, MIN_COLUMN_WIDTH]);
}

/// Catches shrinking below `MIN_COLUMN_WIDTH` in
/// `column_layout::auto_width_columns`, which would make columns unreadable instead
/// of preserving scrollable overflow.
#[test]
fn auto_width_downscale_all_at_min_keeps_overflow() {
    // When even the minimums do not fit, every column stays at 40 and the remainder scrolls.
    let out = layout(
        vec![col("a", 300.0), col("b", 300.0), col("c", 300.0)],
        100.0,
        MoonDataTableWidthPolicy::Fit,
    );
    assert_eq!(
        widths(&out),
        vec![MIN_COLUMN_WIDTH, MIN_COLUMN_WIDTH, MIN_COLUMN_WIDTH]
    );
}

/// Catches ignoring `MoonDataTableColumn::min_width` in the fit-mode water fill, which would
/// shrink a column below the figure its caller measured and cut it. The pinned column stops at
/// its own minimum and the deficit moves to the column without one.
#[test]
fn auto_width_downscale_respects_a_column_min_width() {
    // 300 + 300 in 400: a plain halving would give 200/200; b pins at its 260 instead.
    let out = layout(
        vec![col("a", 300.0), col("b", 300.0).min_width(260.0)],
        400.0,
        MoonDataTableWidthPolicy::Fit,
    );
    assert_eq!(widths(&out), vec![140.0, 260.0]);
}

/// Catches dropping per-column minimums once even they do not fit: each column stops at its own
/// minimum (not the shared 40) and the remainder scrolls.
#[test]
fn auto_width_downscale_keeps_each_min_width_when_minimums_overflow() {
    let out = layout(
        vec![col("a", 300.0).min_width(120.0), col("b", 300.0)],
        100.0,
        MoonDataTableWidthPolicy::Fit,
    );
    assert_eq!(widths(&out), vec![120.0, MIN_COLUMN_WIDTH]);
}

/// A minimum bounds only the shrink: it never raises a width that already fits, and a minimum
/// under the shared floor changes nothing.
#[test]
fn auto_width_min_width_never_raises_a_fitting_width() {
    let out = layout(
        vec![
            col("a", 80.0).min_width(200.0),
            col("b", 100.0).min_width(10.0),
        ],
        180.0,
        MoonDataTableWidthPolicy::Fit,
    );
    assert_eq!(widths(&out), vec![80.0, 100.0]);
}

/// Catches sizing an unmeasured viewport in `column_layout::auto_width_columns`,
/// which would collapse columns on the first frame.
#[test]
fn auto_width_unmeasured_viewport_keeps_base_widths() {
    // On the first frame the viewport is still zero, so base widths must remain untouched.
    let out = layout(
        vec![col("a", 200.0), col("b", 120.0)],
        0.0,
        MoonDataTableWidthPolicy::Fit,
    );
    assert_eq!(widths(&out), vec![200.0, 120.0]);
}

/// Catches omitting `no_grow` from the fixed-width set in
/// `column_layout::auto_width_columns`, which would stretch a deliberately fixed
/// column in a wide viewport.
#[test]
fn auto_width_no_grow_column_keeps_base_width_while_others_stretch() {
    // At 600 pixels, no_grow joins the fixed set and the remaining columns become 250/100/250.
    // The complete vector distinguishes every filter failure, including layouts where all three
    // columns still appear to have grown.
    let out = layout(
        vec![col("a", 100.0), col("b", 100.0).no_grow(), col("c", 100.0)],
        600.0,
        MoonDataTableWidthPolicy::Fit,
    );
    assert_eq!(widths(&out), vec![250.0, 100.0, 250.0]);
    let sum: f32 = widths(&out).iter().sum();
    assert!((sum - 600.0).abs() < 0.5, "sum={sum}");
}

/// Catches exempting `no_grow` columns from the shrink path in
/// `column_layout::auto_width_columns`, which would push the table tail into
/// unnecessary horizontal overflow.
#[test]
fn auto_width_no_grow_column_still_shrinks_on_narrow_viewport() {
    // `no_grow` means "do not stretch", not "hold this width at any cost". The sibling wide
    // viewport test proves that the flag also participates in sizing.
    let out = layout(
        vec![col("a", 200.0), col("b", 200.0).no_grow()],
        200.0,
        MoonDataTableWidthPolicy::Fit,
    );
    let sum: f32 = widths(&out).iter().sum();
    assert!((sum - 200.0).abs() < 0.5, "sum={sum}");
    assert!(
        out[1].width < 200.0,
        "no_grow column must shrink, got {}",
        out[1].width
    );
}

/// Catches removing the reciprocal flag reset from `data_table.rs:MoonDataTableColumn::fill` or
/// `no_grow`, which would allow contradictory sizing instructions and unpredictable widths.
#[test]
fn no_grow_and_fill_are_mutually_exclusive() {
    let a = col("a", 100.0).fill().no_grow();
    assert!(a.no_grow && !a.fill);
    let b = col("b", 100.0).no_grow().fill();
    assert!(b.fill && !b.no_grow);
}

/// Catches routing `MoonDataTableWidthPolicy::Preserve` through the fit downscale branch, which
/// would compress Report columns and leave no horizontal overflow for the scrollbar to navigate.
#[test]
fn preserve_width_policy_keeps_overflowing_declared_widths() {
    let out = layout(
        vec![col("a", 240.0), col("b", 180.0), col("c", 120.0)],
        300.0,
        MoonDataTableWidthPolicy::Preserve,
    );

    assert_eq!(widths(&out), vec![240.0, 180.0, 120.0]);
}

/// Catches restoring the hard-coded `MoonScrollbarVisibility::Hover` render argument, which would
/// make a consumer's always-visible scrollbar request compile but have no visible effect.
#[test]
fn horizontal_scrollbar_visibility_reaches_the_overlay() {
    let source = include_str!("../data_table.rs");
    let implementation = source.split("#[cfg(test)]").next().unwrap_or(source);
    let overlay_call = implementation
        .rsplit_once("moon_scrollbar_overlay_with_palette(")
        .expect("MoonDataTable must render its shared scrollbar overlay")
        .1;
    let overlay_args = overlay_call
        .split_once(") {")
        .expect("the scrollbar overlay call must feed its optional rendered child")
        .0;

    assert!(
        overlay_args.contains("horizontal_scrollbar_visibility")
            && !overlay_args.contains("MoonScrollbarVisibility::Hover"),
        "MoonDataTable must forward the builder-selected horizontal scrollbar visibility"
    );
}

/// Catches restoring the translucent palette hardcode in the row hover path. That regression makes
/// the hovered Screener row nearly indistinguishable in both themes instead of using the shared,
/// opaque `table_hover` role chosen by the active theme.
#[test]
fn data_table_row_hover_uses_the_semantic_theme_role() {
    let source = include_str!("../data_table.rs");
    let implementation = source.split("#[cfg(test)]").next().unwrap_or(source);

    assert!(
        implementation.contains(".hover(|this| this.bg(cx.theme().table_hover))"),
        "MoonDataTable rows must use the shared table_hover theme role"
    );
    assert!(
        !implementation.contains(".hover(|this| this.bg(rgba_from(p.panel_high, 0.28)))"),
        "MoonDataTable must not weaken row hover with a local translucent palette override"
    );
}

/// Catches replacing `data_table.rs:MoonDataTable` root-owned context-menu dispatch with a local
/// child overlay, which would put menus behind neighboring panels and break outside dismissal.
#[test]
fn data_table_context_menu_uses_root_owned_overlay_layer() {
    let source = include_str!("../data_table.rs");
    let implementation = source.split("#[cfg(test)]").next().unwrap_or(source);

    assert!(
        implementation.contains("open_moon_context_menu_with_dismiss(")
            && !implementation.contains("MoonContextMenu::new("),
        "MoonDataTable must open context menus through the Root-owned window layer, not render local menu overlays as table children"
    );
}

/// Catches `data_table.rs:MoonDataTable::render` replacing explicit heights with tier bands,
/// which changes caller-requested row or header geometry at non-unit zoom instead of preserving
/// the historical fit-height behavior.
#[test]
fn explicit_table_heights_keep_the_legacy_fit_height_path() {
    let source = include_str!("../data_table.rs");
    let implementation = source.split("#[cfg(test)]").next().unwrap_or(source);
    assert!(
        implementation.contains("|h| tokens.fit_height(h, 14.0, 5.5)")
            && implementation.contains("|h| tokens.fit_height(h, 11.0, 7.5)"),
        "explicit table heights must retain their fit_height branches instead of using tier defaults"
    );
}

/// Catches removing any controlled-selection guard from
/// `data_table.rs:MoonDataTable::controlled_row_selection`. That regression would let header,
/// cell, row, row-header, or keyboard navigation paint a second selection that the owning view's
/// actions do not target.
#[test]
fn controlled_row_selection_owns_every_internal_selection_path() {
    let source = include_str!("../data_table.rs");
    let implementation = source.split("#[cfg(test)]").next().unwrap_or(source);
    let normalized = implementation
        .split_whitespace()
        .collect::<Vec<_>>()
        .join(" ");

    for required in [
        "if column_selectable { if !controlled_row_selection",
        "if controlled_row_selection { return;",
        "let selected_row = !controlled_row_selection",
        "let selected_cell = if controlled_row_selection",
        "if !controlled_row_selection { state.select_cell",
        "if !controlled_row_selection { state.select_row",
        "if !controlled_row_selection { state_for_header_click.update",
        "let row_header_bg: Background = if row_selected",
    ] {
        assert!(
            normalized.contains(required),
            "controlled row selection must cover every retained selection and highlight path: {required}"
        );
    }
}

/// Catches weakening `data_table.rs:is_select_all_shortcut` to accept any modified A key. That
/// regression would make Shift+Ctrl+A or Alt+Ctrl+A replace the owning view's row selection.
#[test]
fn select_all_shortcut_requires_the_exact_platform_secondary_modifier() {
    let secondary = Modifiers::secondary_key();
    let mut with_shift = secondary;
    with_shift.shift = true;
    let mut with_alt = secondary;
    with_alt.alt = true;

    assert!(is_select_all_shortcut("a", secondary));
    assert!(!is_select_all_shortcut("b", secondary));
    assert!(!is_select_all_shortcut("a", Modifiers::default()));
    assert!(!is_select_all_shortcut("a", with_shift));
    assert!(!is_select_all_shortcut("a", with_alt));
}

/// Catches dropping the banner forward in `data_table.rs:MoonDataRow::as_table_row`, which would
/// render an exchange section heading as an empty grey stripe without its logo, name, or count.
#[test]
fn data_row_conversion_preserves_banner_presence() {
    let row_with_banner = MoonDataRow::new([MoonDataCell::text("placeholder")]).banner(div());
    let row_without_banner = MoonDataRow::new([MoonDataCell::text("placeholder")]);

    assert!(
        row_with_banner.as_table_row().has_banner(),
        "a banner supplied through MoonDataRow must reach MoonTableRow"
    );
    assert!(
        !row_without_banner.as_table_row().has_banner(),
        "a MoonDataRow without a banner must not create one during conversion"
    );
}

/// Stable identifiers for the table roots measured by the gutter probes.
const OVERFLOW_TABLE_ID: &str = "data-table-gutter-overflow";
const FITTED_TABLE_ID: &str = "data-table-gutter-fitted";
const HIDDEN_TABLE_ID: &str = "data-table-gutter-hidden";

/// Choose the column geometry that either exceeds or fits the fixed table viewport.
#[derive(Clone, Copy)]
enum TableWidthCase {
    /// Declared columns require horizontal scrolling in the 200-unit viewport.
    Overflow,
    /// Declared columns stay inside the same 200-unit viewport.
    Fit,
}

/// Render one fixed-size data table and retain its root box through the in-flow prepaint hook.
struct DataTableGutterHarness {
    table_id: &'static str,
    width_case: TableWidthCase,
    visibility: MoonScrollbarVisibility,
    root_bounds: Rc<RefCell<Vec<gpui::Bounds<gpui::Pixels>>>>,
    rows_scroll_handle: gpui::UniformListScrollHandle,
}

impl gpui::Render for DataTableGutterHarness {
    /// Render the configured data-table geometry probe.
    ///
    /// Args:
    ///     _window: Test window hosting the table.
    ///     _cx: Test view context.
    ///
    /// Returns:
    ///     A fixed-size table whose root is captured after its children lay out.
    fn render(
        &mut self,
        _window: &mut gpui::Window,
        _cx: &mut gpui::Context<Self>,
    ) -> impl gpui::IntoElement {
        use gpui::{ParentElement as _, Styled as _};

        let columns = match self.width_case {
            TableWidthCase::Overflow => vec![col("first", 150.0), col("second", 150.0)],
            TableWidthCase::Fit => vec![col("first", 80.0), col("second", 80.0)],
        };
        let sink = self.root_bounds.clone();
        gpui::div()
            .size_full()
            .on_children_prepainted(move |bounds, _, _| *sink.borrow_mut() = bounds)
            .child(
                MoonDataTable::new(self.table_id, 8, |ix, _, _| {
                    MoonDataRow::new([
                        MoonDataCell::text(format!("left-{ix}")),
                        MoonDataCell::text(format!("right-{ix}")),
                    ])
                })
                .bounds(MoonRect::new(0.0, 0.0, 200.0, 160.0))
                .columns(columns)
                .track_scroll(&self.rows_scroll_handle)
                .width_policy(MoonDataTableWidthPolicy::Preserve)
                .horizontal_scrollbar_visibility(self.visibility),
            )
    }
}

/// Lay out a table through enough frames for its horizontal scroll handle to learn the viewport.
///
/// Args:
///     cx: GPUI test context whose active palette has already been selected.
///     table_id: Stable table identity for the probe.
///     width_case: Whether the table columns overflow its fixed viewport.
///     visibility: Horizontal scrollbar visibility policy to exercise.
///
/// Returns:
///     The measured root and rows-list bounds after layout has settled.
fn laid_out_data_table_bounds(
    cx: &mut gpui::TestAppContext,
    table_id: &'static str,
    width_case: TableWidthCase,
    visibility: MoonScrollbarVisibility,
) -> (gpui::Bounds<gpui::Pixels>, gpui::Bounds<gpui::Pixels>) {
    let root_bounds = Rc::new(RefCell::new(Vec::new()));
    let sink = root_bounds.clone();
    let rows_scroll_handle = gpui::UniformListScrollHandle::new();
    let handle_for_view = rows_scroll_handle.clone();
    let window = cx.add_window(move |_, _| DataTableGutterHarness {
        table_id,
        width_case,
        visibility,
        root_bounds: sink,
        rows_scroll_handle: handle_for_view,
    });
    let mut visual = gpui::VisualTestContext::from_window(window.into(), cx);

    for _ in 0..8 {
        visual.update(|window, _| window.refresh());
        visual.run_until_parked();
    }
    let rows = rows_scroll_handle.0.borrow().base_handle.bounds();
    assert!(
        rows.size.height > gpui::px(0.0),
        "data table rows must lay out before their bottom inset is measured"
    );
    let roots = root_bounds.borrow();
    assert_eq!(
        roots.len(),
        1,
        "the geometry harness must have one table child"
    );
    (roots[0], rows)
}

/// Return the unoccupied space between the laid-out rows list and its table root's bottom edge.
///
/// Args:
///     root: Measured table-root bounds.
///     rows: Measured virtual rows-list bounds.
///
/// Returns:
///     The bottom inset the rows list leaves for an overlay track.
fn rows_bottom_inset(
    root: gpui::Bounds<gpui::Pixels>,
    rows: gpui::Bounds<gpui::Pixels>,
) -> gpui::Pixels {
    (root.origin.y + root.size.height) - (rows.origin.y + rows.size.height)
}

/// Catches restoring `.bottom(px(0.0))` in `data_table.rs:MoonDataTable::render`, which would
/// leave the final row under the visible horizontal scrollbar at the end of an overflowing table.
#[gpui::test]
fn overflowing_table_reserves_the_rendered_horizontal_track_in_both_themes(
    cx: &mut gpui::TestAppContext,
) {
    cx.update(crate::init);
    for palette in [MoonPalette::TERMINAL, MoonPalette::LIGHT] {
        cx.update(|cx| MoonTheme::global_mut(cx).palette = palette);
        let expected_track =
            cx.update(|cx| gpui::px(MoonTheme::active_tokens(cx).ui(MOON_SCROLLBAR_TRACK)));
        let (root, rows) = laid_out_data_table_bounds(
            cx,
            OVERFLOW_TABLE_ID,
            TableWidthCase::Overflow,
            MoonScrollbarVisibility::Always,
        );

        assert_eq!(
            rows_bottom_inset(root, rows),
            expected_track,
            "overflowing rows must stop one shared scrollbar-track height above the table bottom in {palette:?}"
        );
    }
}

/// Catches making `horizontal_track_gutter` unconditional in `data_table.rs:MoonDataTable::render`,
/// which would leave an eight-unit dead band under fitting or Hidden-scrollbar tables.
#[gpui::test]
fn tables_without_a_drawn_horizontal_track_keep_rows_flush_in_both_themes(
    cx: &mut gpui::TestAppContext,
) {
    cx.update(crate::init);
    for palette in [MoonPalette::TERMINAL, MoonPalette::LIGHT] {
        cx.update(|cx| MoonTheme::global_mut(cx).palette = palette);
        for (table_id, width_case, visibility) in [
            (
                FITTED_TABLE_ID,
                TableWidthCase::Fit,
                MoonScrollbarVisibility::Always,
            ),
            (
                HIDDEN_TABLE_ID,
                TableWidthCase::Overflow,
                MoonScrollbarVisibility::Hidden,
            ),
        ] {
            let (root, rows) = laid_out_data_table_bounds(cx, table_id, width_case, visibility);
            assert_eq!(
                rows_bottom_inset(root, rows),
                gpui::px(0.0),
                "rows must reach the table bottom without a drawn horizontal track in {palette:?}"
            );
        }
    }
}

/// Record the source cell when GPUI builds its element, before clipping and paint.
#[derive(gpui::IntoElement)]
struct CountedCell {
    key: &'static str,
    built: Rc<RefCell<Vec<&'static str>>>,
}

impl gpui::RenderOnce for CountedCell {
    /// Record the cell and give it content that can be hovered.
    fn render(self, _: &mut gpui::Window, _: &mut gpui::App) -> impl gpui::IntoElement {
        use gpui::Styled as _;
        self.built.borrow_mut().push(self.key);
        div().size_full()
    }
}

/// A scrolled table with a gutter, a wider-than-viewport column and retained order.
#[derive(Clone)]
struct ScrolledTable {
    state: gpui::Entity<MoonDataTableState>,
    columns: Vec<MoonDataTableColumn>,
    built: Rc<RefCell<Vec<&'static str>>>,
    clicks: Rc<RefCell<Vec<(usize, usize)>>>,
}

impl gpui::Render for ScrolledTable {
    /// Supply cells in source order so the displayed indices must survive permutation.
    fn render(
        &mut self,
        _: &mut gpui::Window,
        _: &mut gpui::Context<Self>,
    ) -> impl gpui::IntoElement {
        let built = self.built.clone();
        let clicks = self.clicks.clone();
        MoonDataTable::new("scrolled", 1, move |_, _, _| {
            MoonDataRow::new(["a", "b", "c", "d"].map(|key| {
                MoonDataCell::element(CountedCell {
                    key,
                    built: built.clone(),
                })
                .tooltip(key)
            }))
        })
        .bounds(MoonRect::new(0.0, 0.0, 160.0, 120.0))
        .row_header(true)
        .row_header_width(20.0)
        .columns(self.columns.clone())
        .state(&self.state)
        .width_policy(MoonDataTableWidthPolicy::Preserve)
        .horizontal_scrollbar_visibility(MoonScrollbarVisibility::Always)
        .cell_selectable(true)
        .on_double_click_cell(move |row, col, _, _| clicks.borrow_mut().push((row, col)))
    }
}

/// Open a table with one hidden key remaining in the saved column order.
fn scrolled_fixture(cx: &mut gpui::TestAppContext) -> (VisualTestContext, ScrolledTable) {
    let probe = ScrolledTable {
        columns: vec![
            col("a", 80.0),
            col("b", 100.0),
            col("c", 240.0),
            col("d", 80.0).fill(),
        ],
        state: cx.new(|_| {
            let mut state = MoonDataTableState::new();
            state.set_column_order(["c", "hidden", "a", "d", "b"].map(Into::into));
            state
        }),
        built: Rc::default(),
        clicks: Rc::default(),
    };
    let window = cx.add_window(|_, _| probe.clone());
    (VisualTestContext::from_window(window.into(), cx), probe)
}

/// Catches building clipped cells, losing the skipped width or using the previous
/// offset before GPUI clamps a wheel overshoot. Each assertion sees one draw.
#[gpui::test]
fn scrolled_rows_build_only_intersecting_cells(cx: &mut gpui::TestAppContext) {
    cx.update(crate::init);
    for palette in [MoonPalette::TERMINAL, MoonPalette::LIGHT] {
        cx.update(|cx| MoonTheme::global_mut(cx).palette = palette);
        let (mut visual, probe) = scrolled_fixture(cx);
        let built = &probe.built;
        let state = &probe.state;
        let scroll = cx.read(|cx| state.read(cx).horizontal_scroll_handle());
        // After the 20px gutter, the four cells end at 260, 340, 420 and 520.
        for (x, expected, selector, left) in [
            (0., &["c"][..], "moon-table-cell-0-0", 20.),
            (100., &["c"], "moon-table-cell-0-0", -80.),
            (101., &["c", "a"], "moon-table-cell-0-1", 159.),
            (260., &["a", "d"], "moon-table-cell-0-1", 0.),
            (300., &["a", "d", "b"], "moon-table-cell-0-2", 40.),
            (900., &["d", "b"], "moon-table-cell-0-3", 60.),
        ] {
            scroll.set_offset(point(px(-x), px(0.)));
            built.borrow_mut().clear();
            visual.update(|window, cx| {
                window.refresh();
                window.draw(cx).clear();
            });
            assert_eq!(built.borrow().as_slice(), expected, "scroll {x}");
            assert_eq!(visual.debug_bounds(selector).unwrap().left(), px(left));
        }
    }
}

/// A 1.5-device-pixel border clips the table a half pixel inside its layout.
struct BorderedTable(gpui::Entity<MoonDataTableState>);

impl gpui::Render for BorderedTable {
    /// Constrain a 100px table between two fractional mask edges at 2x.
    fn render(
        &mut self,
        _: &mut gpui::Window,
        cx: &mut gpui::Context<Self>,
    ) -> impl gpui::IntoElement {
        use gpui::{ParentElement as _, Styled as _};

        div().size_full().child(
            div()
                .w(px(101.))
                .h(px(120.))
                .border(px(0.75))
                .border_color(rgba_from(MoonPalette::active(cx).border, 1.))
                .overflow_hidden()
                .child(
                    MoonDataTable::new("bordered", 1, |_, _, _| {
                        MoonDataRow::new(["A", "B", "C"].map(MoonDataCell::text))
                    })
                    .columns([col("a", 100.), col("b", 99.), col("c", 100.)])
                    .width_policy(MoonDataTableWidthPolicy::Preserve)
                    .state(&self.0),
                ),
        )
    }
}

/// Catches rounding the distance to the clip to zero. GPUI paints the
/// outermost device pixel at both ends of a fractional mask.
#[gpui::test]
fn scrolled_cells_keep_the_last_pixel_under_a_fractional_clip(cx: &mut gpui::TestAppContext) {
    cx.update(crate::init);
    for palette in [MoonPalette::TERMINAL, MoonPalette::LIGHT] {
        cx.update(|cx| MoonTheme::global_mut(cx).palette = palette);
        let state = cx.new(|_| MoonDataTableState::new());
        let window = cx.add_window(|_, _| BorderedTable(state.clone()));
        let mut visual = VisualTestContext::from_window(window.into(), cx);
        let scroll = cx.read(|cx| state.read(cx).horizontal_scroll_handle());
        scroll.set_offset(point(px(-99.5), px(0.)));
        settle(&mut visual);
        // The layout spans 0.5..100.5, the mask 0.75..100.25.
        assert_eq!(scroll.bounds().size.width, px(100.));
        assert_eq!(
            visual.debug_bounds("moon-table-cell-0-0").unwrap().right(),
            px(1.)
        );
        assert_eq!(
            visual.debug_bounds("moon-table-cell-0-2").unwrap().left(),
            px(100.)
        );
    }
}

/// Catches stale order after a header drop and a stale horizontal offset
/// when a caller hides every column and then restores them.
#[gpui::test]
fn scrolled_header_drag_reorders_only_the_exposed_cells(cx: &mut gpui::TestAppContext) {
    cx.update(crate::init);
    for palette in [MoonPalette::TERMINAL, MoonPalette::LIGHT] {
        cx.update(|cx| MoonTheme::global_mut(cx).palette = palette);
        let (mut visual, probe) = scrolled_fixture(cx);
        let scroll = cx.read(|cx| probe.state.read(cx).horizontal_scroll_handle());
        scroll.set_offset(point(px(-260.), px(0.)));
        settle(&mut visual);
        let modifiers = Modifiers::none();
        let start = point(px(120.), px(10.));
        let end = point(px(40.), px(10.));
        visual.simulate_mouse_down(start, MouseButton::Left, modifiers);
        visual.simulate_mouse_move(point(px(110.), px(10.)), MouseButton::Left, modifiers);
        visual.simulate_mouse_move(end, MouseButton::Left, modifiers);
        visual.simulate_frame();
        assert_eq!(
            visual.debug_bounds("moon-table-cell-0-1").unwrap().left(),
            px(0.)
        );
        visual.simulate_mouse_up(end, MouseButton::Left, modifiers);
        probe.built.borrow_mut().clear();
        visual.update(|window, cx| {
            window.refresh();
            window.draw(cx).clear();
        });
        assert_eq!(*probe.built.borrow(), ["d", "a"]);
        let root = visual.update(|window, _| window.root::<ScrolledTable>().flatten().unwrap());
        root.update(&mut visual, |table, cx| {
            table.columns.clear();
            cx.notify();
        });
        settle(&mut visual);
        assert_eq!(scroll.offset().x, px(0.));
        root.update(&mut visual, |table, cx| {
            table.columns = probe.columns.clone();
            cx.notify();
        });
        settle(&mut visual);
        assert_eq!(
            visual.debug_bounds("moon-table-cell-0-0").unwrap().left(),
            px(20.)
        );
    }
}

/// Catches rebasing the first scrolled cell to index zero, or dropping a newly
/// exposed edge cell for a frame when the wheel or scrollbar moves.
#[gpui::test]
fn horizontal_input_keeps_the_displayed_cell_identity(cx: &mut gpui::TestAppContext) {
    cx.update(crate::init);
    for palette in [MoonPalette::TERMINAL, MoonPalette::LIGHT] {
        cx.update(|cx| MoonTheme::global_mut(cx).palette = palette);
        let (mut visual, probe) = scrolled_fixture(cx);
        let state = &probe.state;
        let clicks = &probe.clicks;
        settle(&mut visual);
        let pos = point(px(80.), px(40.));
        visual.simulate_mouse_move(pos, None, Modifiers::none());
        visual.simulate_event(gpui::ScrollWheelEvent {
            position: pos,
            delta: gpui::ScrollDelta::Pixels(point(px(-300.), px(0.))),
            ..Default::default()
        });
        visual.simulate_frame();
        let cell = visual.debug_bounds("moon-table-cell-0-2").unwrap();
        assert_eq!(cell.left(), px(40.));
        let position = cell.center();
        let modifiers = Modifiers::none();
        visual.simulate_click(position, modifiers);
        assert_eq!(cx.read(|cx| state.read(cx).selected_cell), Some((0, 2)));
        visual.simulate_event(gpui::MouseDownEvent {
            position,
            button: MouseButton::Left,
            modifiers,
            click_count: 2,
            first_mouse: false,
        });
        visual.simulate_event(gpui::MouseUpEvent {
            position,
            button: MouseButton::Left,
            modifiers,
            click_count: 2,
        });
        assert_eq!(*clicks.borrow(), [(0, 2)]);
        visual.simulate_mouse_down(position, MouseButton::Right, modifiers);
        visual.simulate_mouse_up(position, MouseButton::Right, modifiers);
        assert_eq!(
            cx.read(|cx| state.read(cx).right_clicked_cell),
            Some((0, 2))
        );
        visual.simulate_keystrokes("right");
        visual.simulate_frame();
        assert_eq!(cx.read(|cx| state.read(cx).selected_cell), Some((0, 3)));
        assert_eq!(
            visual.debug_bounds("moon-table-cell-0-3").unwrap().left(),
            px(120.)
        );
        visual.simulate_mouse_move(point(px(2.), px(100.)), None, modifiers);
        settle(&mut visual);
        visual.simulate_mouse_move(position, None, modifiers);
        settle(&mut visual);
        cx.background_executor
            .advance_clock(Duration::from_millis(900));
        settle(&mut visual);
        assert!(visual.debug_bounds("moon-table-cell-tooltip:d").is_some());
        let track = point(px(2.), px(116.));
        visual.simulate_mouse_move(track, None, modifiers);
        visual.simulate_click(track, modifiers);
        visual.simulate_frame();
        assert_eq!(
            visual.debug_bounds("moon-table-cell-0-0").unwrap().left(),
            px(20.)
        );
    }
}

/// Stable identity of the header-edge probe table.
const HEADER_EDGE_TABLE_ID: &str = "data-table-header-edge";

/// Keys of the header-edge probe columns, in visual order.
const HEADER_EDGE_KEYS: [&str; 3] = ["first", "second", "last"];

/// Render a three-column table whose every column keeps the default resizable flag; the last one
/// is narrowed to the minimum under a long title.
struct HeaderEdgeHarness;

impl gpui::Render for HeaderEdgeHarness {
    /// Render the header-edge probe table.
    ///
    /// Args:
    ///     _window: Test window hosting the table.
    ///     _cx: Test view context.
    ///
    /// Returns:
    ///     A fixed-size table with three resizable columns.
    fn render(
        &mut self,
        _window: &mut gpui::Window,
        _cx: &mut gpui::Context<Self>,
    ) -> impl gpui::IntoElement {
        use gpui::{ParentElement as _, Styled as _};

        gpui::div().size_full().child(
            MoonDataTable::new(HEADER_EDGE_TABLE_ID, 2, |ix, _, _| {
                MoonDataRow::new([
                    MoonDataCell::text(format!("a-{ix}")),
                    MoonDataCell::text(format!("b-{ix}")),
                    MoonDataCell::text(format!("c-{ix}")),
                ])
            })
            .bounds(MoonRect::new(0.0, 0.0, 300.0, 120.0))
            .columns([
                col(HEADER_EDGE_KEYS[0], 100.0),
                col(HEADER_EDGE_KEYS[1], 100.0),
                // The narrowest width a drag allows, with a title far wider than it.
                MoonDataTableColumn::new(HEADER_EDGE_KEYS[2], "PROFIT USDT TOTAL", 40.0),
            ])
            .width_policy(MoonDataTableWidthPolicy::Preserve),
        )
    }
}

/// Read one header probe's laid-out bounds.
///
/// Args:
///     visual: Test window context after layout.
///     part: Probe part name (`resize`, `resize-mark` or `header-title`).
///     key: Column key.
///
/// Returns:
///     The probe's bounds; panics when it was not painted.
fn header_probe(
    visual: &mut gpui::VisualTestContext,
    part: &str,
    key: &str,
) -> gpui::Bounds<gpui::Pixels> {
    let selector = Box::leak(format!("{HEADER_EDGE_TABLE_ID}:{part}:{key}").into_boxed_str());
    visual
        .debug_bounds(selector)
        .unwrap_or_else(|| panic!("{selector} must be painted"))
}

/// Drive a few frames so hover and layout settle.
fn settle(visual: &mut gpui::VisualTestContext) {
    for _ in 0..4 {
        visual.update(|window, _| window.refresh());
        visual.run_until_parked();
    }
}

/// Render a row and its dividers so the probes see the actual header and body layout.
struct ResizeHarness {
    state: gpui::Entity<MoonDataTableState>,
    policy: MoonDataTableWidthPolicy,
    viewport: f32,
    columns: [MoonDataTableColumn; 4],
}

impl gpui::Render for ResizeHarness {
    /// Render a row with measurable edges under the configured dividers.
    fn render(
        &mut self,
        _: &mut gpui::Window,
        _: &mut gpui::Context<Self>,
    ) -> impl gpui::IntoElement {
        MoonDataTable::new("probe", 1, |_, _, _| {
            MoonDataRow::new(["A", "B", "C", "D"].map(MoonDataCell::text))
        })
        .bounds(MoonRect::new(0.0, 0.0, self.viewport, 120.0))
        .columns(self.columns.clone())
        .state(&self.state)
        .width_policy(self.policy)
    }
}

/// Open the proportional layout without a dedicated filler.
fn resize_table(
    cx: &mut gpui::TestAppContext,
    policy: MoonDataTableWidthPolicy,
    saved: &[f32],
) -> (VisualTestContext, gpui::Entity<MoonDataTableState>) {
    resize_fixture(
        cx,
        policy,
        saved,
        480.0,
        [
            col("a", 120.0),
            col("b", 120.0).min_width(120.0),
            col("c", 60.0),
            col("d", 60.0),
        ],
    )
}

/// Open a table with optional saved widths and wait for its viewport measurement.
fn resize_fixture(
    cx: &mut gpui::TestAppContext,
    policy: MoonDataTableWidthPolicy,
    saved: &[f32],
    viewport: f32,
    columns: [MoonDataTableColumn; 4],
) -> (VisualTestContext, gpui::Entity<MoonDataTableState>) {
    let state = cx.new(|_| {
        let mut state = MoonDataTableState::new();
        for (key, width) in ["a", "b", "c", "d"].into_iter().zip(saved) {
            state.column_widths.insert(key.to_owned(), *width);
        }
        state
    });
    let window = cx.add_window(|_, _| ResizeHarness {
        state: state.clone(),
        policy,
        viewport,
        columns,
    });
    let mut visual = VisualTestContext::from_window(window.into(), cx);
    settle(&mut visual);
    (visual, state)
}

/// Read the four body edges independently of the resize handles driving the gesture.
fn edges(visual: &mut VisualTestContext) -> [f32; 4] {
    [
        "moon-table-cell-0-0",
        "moon-table-cell-0-1",
        "moon-table-cell-0-2",
        "moon-table-cell-0-3",
    ]
    .map(|name| f32::from(visual.debug_bounds(name).expect("visible cell").right()))
}

/// Drag the grabbed point on a divider through each offset and check for a release jump.
fn drag_divider(
    visual: &mut VisualTestContext,
    strip: &'static str,
    moves: impl IntoIterator<Item = (f32, [f32; 4])>,
) {
    let start = visual.debug_bounds(strip).unwrap().center();
    visual.simulate_mouse_down(start, MouseButton::Left, Modifiers::none());
    let mut position = start;
    for (dx, expected) in moves {
        position.x = start.x + px(dx);
        visual.simulate_mouse_move(position, MouseButton::Left, Modifiers::none());
        settle(visual);
        assert_eq!(edges(visual), expected, "{strip} at {dx}");
        assert_eq!(visual.debug_bounds(strip).unwrap().center().x, position.x);
    }
    let before = edges(visual);
    visual.simulate_mouse_up(position, MouseButton::Left, Modifiers::none());
    settle(visual);
    assert_eq!(edges(visual), before);
}

/// Catches losing the fill declaration at mouse-down, splitting a drag with an
/// ordinary neighbour or moving the prefix when the filler moves to the front.
#[gpui::test]
fn saved_filler_absorbs_divider_moves_in_both_directions(cx: &mut gpui::TestAppContext) {
    cx.update(crate::init);
    for palette in [MoonPalette::TERMINAL, MoonPalette::LIGHT] {
        cx.update(|cx| MoonTheme::global_mut(cx).palette = palette);
        for policy in [
            MoonDataTableWidthPolicy::Fit,
            MoonDataTableWidthPolicy::Preserve,
        ] {
            let (mut visual, state) = resize_fixture(
                cx,
                policy,
                &[80.0, 100.0, 60.0, 60.0],
                500.0,
                [
                    col("a", 80.0),
                    col("b", 100.0),
                    col("c", 60.0),
                    col("d", 60.0).fill(),
                ],
            );
            drag_divider(
                &mut visual,
                "probe:resize:b",
                [
                    (-30.0, [80.0, 150.0, 210.0, 500.0]),
                    (30.0, [80.0, 210.0, 270.0, 500.0]),
                ],
            );
            drag_divider(
                &mut visual,
                "probe:resize:b",
                [(-30.0, [80.0, 180.0, 240.0, 500.0])],
            );
            for dx in [-30.0, 30.0, 0.0] {
                let drawn = set_width(&mut visual, &state, "b", 100.0 + dx);
                assert_eq!(drawn, [80.0, 180.0 + dx, 240.0 + dx, 500.0]);
                update_probe(&mut visual, |probe| probe.viewport = 501.0);
                assert_eq!(edges(&mut visual), [80.0, 180.0 + dx, 240.0 + dx, 501.0]);
                update_probe(&mut visual, |probe| probe.viewport = 500.0);
            }
            visual.update(|_, cx| {
                state.update(cx, |state, cx| {
                    state.set_column_order(["d", "a", "b", "c"].map(Into::into));
                    cx.notify();
                })
            });
            settle(&mut visual);
            drag_divider(
                &mut visual,
                "probe:resize:b",
                [(-30.0, [260.0, 340.0, 410.0, 500.0])],
            );
        }
    }
}

/// Change the table inputs and draw until the viewport measurement has settled.
fn update_probe(visual: &mut VisualTestContext, change: impl FnOnce(&mut ResizeHarness)) {
    visual.update(|window, cx| {
        window
            .root::<ResizeHarness>()
            .flatten()
            .unwrap()
            .update(cx, |probe, cx| {
                change(probe);
                cx.notify();
            });
    });
    settle(visual);
}

/// Apply a caller edit and measure the actual body edges after layout settles.
fn set_width(
    visual: &mut VisualTestContext,
    state: &gpui::Entity<MoonDataTableState>,
    key: &str,
    width: f32,
) -> [f32; 4] {
    visual.update(|_, cx| {
        state.update(cx, |state, cx| {
            state.set_column_width(key, width);
            cx.notify();
        })
    });
    settle(visual);
    edges(visual)
}

/// Catches editing from the stored prefix instead of the fitted one, or consuming
/// an existing scroll range as if the filler had that much spare width.
#[gpui::test]
fn width_edits_start_from_the_drawn_prefix_and_preserve_existing_scroll(
    cx: &mut gpui::TestAppContext,
) {
    cx.update(crate::init);
    let columns = || {
        [
            col("a", 80.0),
            col("b", 100.0),
            col("c", 60.0),
            col("d", 60.0).fill(),
        ]
    };
    for palette in [MoonPalette::TERMINAL, MoonPalette::LIGHT] {
        cx.update(|cx| MoonTheme::global_mut(cx).palette = palette);
        let (mut visual, state) = resize_fixture(
            cx,
            MoonDataTableWidthPolicy::Fit,
            &[200.0; 4],
            600.0,
            columns(),
        );
        assert_eq!(edges(&mut visual), [150.0, 300.0, 450.0, 600.0]);
        assert_eq!(
            set_width(&mut visual, &state, "b", 190.0),
            [150.0, 340.0, 490.0, 600.0]
        );
        assert_eq!(
            set_width(&mut visual, &state, "b", 120.0),
            [150.0, 270.0, 420.0, 600.0]
        );

        let (mut visual, state) = resize_fixture(
            cx,
            MoonDataTableWidthPolicy::Preserve,
            &[80.0, 300.0, 60.0, 200.0],
            500.0,
            columns(),
        );
        assert_eq!(
            set_width(&mut visual, &state, "b", 290.0),
            [80.0, 370.0, 430.0, 630.0]
        );
        drag_divider(
            &mut visual,
            "probe:resize:b",
            [(30.0, [80.0, 400.0, 460.0, 660.0])],
        );
        assert_eq!(cx.read(|cx| state.read(cx).column_widths["d"]), 200.0);

        let (mut visual, state) = resize_fixture(
            cx,
            MoonDataTableWidthPolicy::Fit,
            &[80.0, 100.0, 60.0, 260.0],
            500.0,
            columns(),
        );
        assert_eq!(
            set_width(&mut visual, &state, "d", 290.0),
            [80.0, 180.0, 240.0, 530.0]
        );
        assert_eq!(
            set_width(&mut visual, &state, "d", 60.0),
            [80.0, 180.0, 240.0, 500.0]
        );
        let (mut visual, state) = resize_fixture(
            cx,
            MoonDataTableWidthPolicy::Fit,
            &[80.0, 100.0, 60.0, 60.0],
            500.0,
            columns(),
        );
        visual.update(|_, cx| {
            state.update(cx, |state, cx| {
                state.column_widths.remove("a");
                cx.notify();
            })
        });
        settle(&mut visual);
        assert_eq!(edges(&mut visual), [280.0, 380.0, 440.0, 500.0]);
        assert_eq!(
            set_width(&mut visual, &state, "b", 80.0),
            [280.0, 360.0, 420.0, 500.0]
        );
    }
}

/// Catches replacing one setter with the next, reintroducing a stored filler
/// width, or replaying an absolute edit after the window has become too narrow.
#[gpui::test]
fn sequential_width_edits_share_the_same_filler_and_refit_on_resize(cx: &mut gpui::TestAppContext) {
    cx.update(crate::init);
    for palette in [MoonPalette::TERMINAL, MoonPalette::LIGHT] {
        cx.update(|cx| MoonTheme::global_mut(cx).palette = palette);
        for policy in [
            MoonDataTableWidthPolicy::Fit,
            MoonDataTableWidthPolicy::Preserve,
        ] {
            let (mut visual, state) = resize_fixture(
                cx,
                policy,
                &[80.0, 100.0, 60.0, 260.0],
                500.0,
                [
                    col("a", 80.0),
                    col("b", 100.0),
                    col("c", 60.0),
                    col("d", 60.0).fill(),
                ],
            );
            assert_eq!(
                set_width(&mut visual, &state, "b", 130.0),
                [80.0, 210.0, 270.0, 500.0]
            );
            assert_eq!(
                set_width(&mut visual, &state, "a", 90.0),
                [90.0, 220.0, 280.0, 500.0]
            );
            update_probe(&mut visual, |probe| probe.viewport = 250.0);
            let expected = match policy {
                MoonDataTableWidthPolicy::Fit => [43.0, 105.0, 145.0, 250.0],
                MoonDataTableWidthPolicy::Preserve => {
                    // Bring the fourth cell into view while keeping the first
                    // partially visible, then verify all four translated edges.
                    let scroll = cx.read(|cx| state.read(cx).horizontal_scroll_handle());
                    assert_eq!(scroll.max_offset().x, px(250.0));
                    scroll.set_offset(point(px(-40.0), px(0.0)));
                    settle(&mut visual);
                    [50.0, 180.0, 240.0, 460.0]
                }
            };
            assert_eq!(edges(&mut visual), expected);
            update_probe(&mut visual, |probe| probe.viewport = 500.0);
            assert_eq!(edges(&mut visual), [90.0, 220.0, 280.0, 500.0]);
        }
    }
}

/// Catches marking the entire suffix as saved before the first move, which would
/// grow the saved filler even though its neighbour still has automatic width.
#[gpui::test]
fn drag_prefers_the_untouched_neighbour_of_a_saved_filler(cx: &mut gpui::TestAppContext) {
    cx.update(crate::init);
    for palette in [MoonPalette::TERMINAL, MoonPalette::LIGHT] {
        cx.update(|cx| MoonTheme::global_mut(cx).palette = palette);
        let (mut visual, state) = resize_fixture(
            cx,
            MoonDataTableWidthPolicy::Fit,
            &[80.0, 100.0, 60.0, 60.0],
            500.0,
            [
                col("a", 80.0),
                col("b", 100.0),
                col("c", 60.0),
                col("d", 60.0).fill(),
            ],
        );
        visual.update(|_, cx| {
            state.update(cx, |state, cx| {
                state.column_widths.remove("c");
                cx.notify();
            })
        });
        settle(&mut visual);
        drag_divider(
            &mut visual,
            "probe:resize:b",
            [
                (-30.0, [80.0, 150.0, 440.0, 500.0]),
                (30.0, [80.0, 210.0, 440.0, 500.0]),
                (-10.0, [80.0, 170.0, 440.0, 500.0]),
            ],
        );
    }
}

/// Catches overriding a caller's temporary content floor or forgetting the
/// drawn filler width when the caller clears its preference between moves.
#[gpui::test]
fn drag_keeps_the_drawn_filler_when_the_caller_strips_its_width(cx: &mut gpui::TestAppContext) {
    cx.update(crate::init);
    for palette in [MoonPalette::TERMINAL, MoonPalette::LIGHT] {
        cx.update(|cx| MoonTheme::global_mut(cx).palette = palette);
        let (mut visual, state) = resize_fixture(
            cx,
            MoonDataTableWidthPolicy::Fit,
            &[80.0, 100.0, 60.0, 60.0],
            500.0,
            [
                col("a", 80.0),
                col("b", 100.0).min_width(90.0),
                col("c", 60.0),
                col("d", 60.0).fill(),
            ],
        );
        let mut pointer = visual.debug_bounds("probe:resize:b").unwrap().center();
        visual.simulate_mouse_down(pointer, MouseButton::Left, Modifiers::none());
        pointer.x -= px(30.0);
        visual.simulate_mouse_move(pointer, MouseButton::Left, Modifiers::none());
        visual.update(|_, cx| {
            state.update(cx, |state, cx| {
                state.column_widths.remove("d");
                cx.notify();
            })
        });
        settle(&mut visual);
        assert_eq!(edges(&mut visual), [80.0, 150.0, 210.0, 500.0]);
        visual.update(|_, cx| {
            state.update(cx, |state, cx| {
                state.column_widths.insert("b".into(), 90.0);
                cx.notify();
            })
        });
        settle(&mut visual);
        assert_eq!(
            visual
                .debug_bounds("moon-table-cell-0-1")
                .unwrap()
                .size
                .width,
            px(90.0)
        );
        visual.simulate_mouse_up(pointer, MouseButton::Left, Modifiers::none());
        settle(&mut visual);
        assert_eq!(edges(&mut visual), [80.0, 170.0, 230.0, 500.0]);
    }
}

/// Catches using a restored width as the first drag's floor after a narrow
/// viewport makes the caller raise its Fit minimum to the saved width.
#[gpui::test]
fn restored_overflow_can_shrink_on_the_first_press(cx: &mut gpui::TestAppContext) {
    cx.update(crate::init);
    for palette in [MoonPalette::TERMINAL, MoonPalette::LIGHT] {
        cx.update(|cx| MoonTheme::global_mut(cx).palette = palette);
        let (mut visual, state) = resize_fixture(
            cx,
            MoonDataTableWidthPolicy::Fit,
            &[110.0, 130.0, 110.0, 110.0],
            400.0,
            [
                col("a", 110.0).min_width(110.0),
                col("b", 110.0).min_width(100.0),
                col("c", 110.0).min_width(110.0),
                col("d", 110.0).min_width(110.0),
            ],
        );
        update_probe(&mut visual, |probe| probe.columns[1].min_width = 130.0);
        assert_eq!(edges(&mut visual), [110.0, 240.0, 350.0, 460.0]);
        let start = visual.debug_bounds("probe:resize:b").unwrap().center();
        visual.simulate_mouse_down(start, MouseButton::Left, Modifiers::none());
        let position = point(start.x - px(10.0), start.y);
        visual.simulate_mouse_move(position, MouseButton::Left, Modifiers::none());
        let saved = cx.read(|cx| state.read(cx).column_widths["b"]);
        assert_eq!(saved, 120.0);
        update_probe(&mut visual, |probe| probe.columns[1].min_width = saved);
        visual.simulate_mouse_up(position, MouseButton::Left, Modifiers::none());
        settle(&mut visual);
        assert_eq!(edges(&mut visual), [110.0, 230.0, 340.0, 450.0]);
    }
}

/// Catches limiting a Fit divider to what the suffix can give, or refitting the
/// whole table on release and losing the width the user just chose.
#[gpui::test]
fn fit_divider_scrolls_past_the_right_hand_minimums(cx: &mut gpui::TestAppContext) {
    cx.update(crate::init);
    for palette in [MoonPalette::TERMINAL, MoonPalette::LIGHT] {
        cx.update(|cx| MoonTheme::global_mut(cx).palette = palette);
        let (mut visual, state) = resize_fixture(
            cx,
            MoonDataTableWidthPolicy::Fit,
            &[150.0, 41.0, 150.0, 150.0],
            400.0,
            [
                col("a", 150.0).min_width(110.0),
                col("b", 150.0).min_width(100.0),
                col("c", 150.0).min_width(110.0),
                col("d", 150.0).min_width(110.0),
            ],
        );
        assert_eq!(edges(&mut visual), [110.0, 210.0, 320.0, 430.0]);
        let strip = "probe:resize:b";
        let start = visual.debug_bounds(strip).unwrap().center();
        visual.simulate_mouse_down(start, MouseButton::Left, Modifiers::none());
        let mut position = start;
        for dx in [5.0_f32, 30.0, 60.0, -50.0, 30.0] {
            position.x = start.x + px(dx);
            visual.simulate_mouse_move(position, MouseButton::Left, Modifiers::none());
            settle(&mut visual);
            let moved = dx.max(0.0);
            assert_eq!(
                edges(&mut visual),
                [110.0, 210.0 + moved, 320.0 + moved, 430.0 + moved]
            );
            assert_eq!(
                cx.read(|cx| state.read(cx).column_widths["b"]),
                100.0 + moved
            );
        }
        visual.simulate_mouse_up(position, MouseButton::Left, Modifiers::none());
        settle(&mut visual);
        assert_eq!(edges(&mut visual), [110.0, 240.0, 350.0, 460.0]);
        let scroll = cx.read(|cx| state.read(cx).horizontal_scroll_handle());
        assert_eq!(scroll.max_offset().x, px(60.0));
        // A consumer can derive new minimums from the just-saved widths.
        for minimum in [115.0, 130.0] {
            update_probe(&mut visual, |probe| probe.columns[1].min_width = minimum);
            assert_eq!(edges(&mut visual), [110.0, 240.0, 350.0, 460.0]);
        }
        let start = visual.debug_bounds(strip).unwrap().center();
        visual.simulate_mouse_down(start, MouseButton::Left, Modifiers::none());
        let position = point(start.x - px(30.0), start.y);
        visual.simulate_mouse_move(position, MouseButton::Left, Modifiers::none());
        let saved = cx.read(|cx| state.read(cx).column_widths["b"]);
        assert_eq!(saved, 100.0);
        update_probe(&mut visual, |probe| probe.columns[1].min_width = saved);
        assert_eq!(edges(&mut visual), [110.0, 210.0, 320.0, 430.0]);
        visual.simulate_mouse_up(position, MouseButton::Left, Modifiers::none());
        settle(&mut visual);
        assert_eq!(edges(&mut visual), [110.0, 210.0, 320.0, 430.0]);

        let (mut visual, state) = resize_fixture(
            cx,
            MoonDataTableWidthPolicy::Fit,
            &[],
            400.0,
            [
                col("a", 100.0),
                col("b", 100.0),
                col("c", 100.0).min_width(90.0),
                col("d", 100.0).min_width(90.0),
            ],
        );
        drag_divider(
            &mut visual,
            strip,
            [
                (30.0, [100.0, 230.0, 320.0, 410.0]),
                (0.0, [100.0, 200.0, 300.0, 400.0]),
                (30.0, [100.0, 230.0, 320.0, 410.0]),
            ],
        );
        // A smaller row-header gutter can free space without a viewport resize.
        let wider = visual.update(|window, cx| {
            let probe = window.root::<ResizeHarness>().flatten().unwrap();
            state.read(cx).layout_columns(
                probe.read(cx).columns.to_vec(),
                430.0,
                MoonDataTableWidthPolicy::Fit,
                window,
            )
        });
        assert_eq!(widths(&wider).iter().sum::<f32>(), 430.0);
    }
}

/// Catches re-scaling the prefix, compounding the tail on reversal, and reusing stale saved
/// widths on the next press. The right edge must stay filled at every pointer position.
#[gpui::test]
fn saved_divider_tracks_every_move_and_the_next_press(cx: &mut gpui::TestAppContext) {
    cx.update(crate::init);
    for palette in [MoonPalette::TERMINAL, MoonPalette::LIGHT] {
        cx.update(|cx| MoonTheme::global_mut(cx).palette = palette);
        let (mut visual, _) = resize_table(
            cx,
            MoonDataTableWidthPolicy::Preserve,
            &[120.0, 120.0, 60.0, 60.0],
        );
        let steps = (1..=10).chain([0, 10]).map(|step| {
            let dx = -8.0 * step as f32;
            (dx, [160.0, 320.0 + dx, 400.0 + dx / 2.0, 480.0])
        });
        drag_divider(&mut visual, "probe:resize:b", steps);
        drag_divider(
            &mut visual,
            "probe:resize:c",
            [(-1.0, [160.0, 240.0, 359.0, 480.0])],
        );
    }
}

/// Catches a first resize that freezes the tail instead of distributing the released width.
#[gpui::test]
fn first_divider_drag_grows_only_the_tail(cx: &mut gpui::TestAppContext) {
    cx.update(crate::init);
    for palette in [MoonPalette::TERMINAL, MoonPalette::LIGHT] {
        cx.update(|cx| MoonTheme::global_mut(cx).palette = palette);
        let (mut visual, _) = resize_table(cx, MoonDataTableWidthPolicy::Fit, &[]);
        drag_divider(
            &mut visual,
            "probe:resize:a",
            [
                (-40.0, [120.0, 300.0, 390.0, 480.0]),
                (-80.0, [80.0, 280.0, 380.0, 480.0]),
            ],
        );
        // The two right columns share a one-pixel deficit on GPUI's 2x test display.
        drag_divider(
            &mut visual,
            "probe:resize:b",
            [(1.0, [80.0, 281.0, 380.5, 480.0])],
        );
    }
}

/// Catches Fit inflating a previously narrowed neighbour in response to a one-pixel drag.
#[gpui::test]
fn widening_respects_already_narrow_columns(cx: &mut gpui::TestAppContext) {
    cx.update(crate::init);
    for palette in [MoonPalette::TERMINAL, MoonPalette::LIGHT] {
        cx.update(|cx| MoonTheme::global_mut(cx).palette = palette);
        let (mut visual, _) = resize_table(
            cx,
            MoonDataTableWidthPolicy::Fit,
            &[160.0, 60.0, 130.0, 130.0],
        );
        drag_divider(
            &mut visual,
            "probe:resize:a",
            [(1.0, [161.0, 221.0, 350.5, 480.0])],
        );
        let (mut visual, _) = resize_table(
            cx,
            MoonDataTableWidthPolicy::Fit,
            &[160.0, 28.0, 146.0, 146.0],
        );
        drag_divider(
            &mut visual,
            "probe:resize:b",
            [(1.0, [160.0, 189.0, 334.5, 480.0])],
        );
    }
}

/// Catches a last divider snapping back before release, or redistributing its slack
/// to ordinary saved columns in the presence of a filler.
#[gpui::test]
fn last_divider_shares_space_only_after_release(cx: &mut gpui::TestAppContext) {
    cx.update(crate::init);
    for palette in [MoonPalette::TERMINAL, MoonPalette::LIGHT] {
        cx.update(|cx| MoonTheme::global_mut(cx).palette = palette);
        // Without a filler, 160:160:80:50 scales to half-pixel edges at 2x.
        for (last, released, saved) in [
            (col("d", 60.0), [170.5, 341.5, 426.5, 480.0], 53.5),
            (col("d", 60.0).fill(), [160.0, 320.0, 400.0, 480.0], 80.0),
        ] {
            let (mut visual, state) = resize_fixture(
                cx,
                MoonDataTableWidthPolicy::Preserve,
                &[],
                480.0,
                [col("a", 120.0), col("b", 120.0), col("c", 60.0), last],
            );
            let mut pointer = visual.debug_bounds("probe:resize:d").unwrap().center();
            visual.simulate_mouse_down(pointer, MouseButton::Left, Modifiers::none());
            pointer.x -= px(30.0);
            visual.simulate_mouse_move(pointer, MouseButton::Left, Modifiers::none());
            settle(&mut visual);
            assert_eq!(edges(&mut visual), [160.0, 320.0, 400.0, 450.0]);
            visual.simulate_mouse_up(pointer, MouseButton::Left, Modifiers::none());
            settle(&mut visual);
            assert_eq!(edges(&mut visual), released);
            assert_eq!(cx.read(|cx| state.read(cx).column_widths["d"]), saved);
        }
    }
}

/// Catches using unscrolled coordinates or shrinking the tail in Preserve mode.
#[gpui::test]
fn scrolled_drag_pushes_the_tail_and_keeps_the_scroll_offset(cx: &mut gpui::TestAppContext) {
    cx.update(crate::init);
    for palette in [MoonPalette::TERMINAL, MoonPalette::LIGHT] {
        cx.update(|cx| MoonTheme::global_mut(cx).palette = palette);
        let (mut visual, state) = resize_table(
            cx,
            MoonDataTableWidthPolicy::Preserve,
            &[180.0, 180.0, 120.0, 120.0],
        );
        let scroll = cx.read(|cx| state.read(cx).horizontal_scroll_handle());
        scroll.set_offset(point(px(-60.0), px(0.0)));
        settle(&mut visual);
        drag_divider(
            &mut visual,
            "probe:resize:b",
            [(20.0, [120.0, 320.0, 440.0, 560.0])],
        );
        assert_eq!(scroll.offset().x, px(-60.0));
    }
}

/// Catches a resize press swallowing plain or Shift double-click, leaving saved widths stuck.
#[gpui::test]
fn divider_double_click_resets_one_or_all_widths(cx: &mut gpui::TestAppContext) {
    cx.update(crate::init);
    for palette in [MoonPalette::TERMINAL, MoonPalette::LIGHT] {
        cx.update(|cx| MoonTheme::global_mut(cx).palette = palette);
        let (mut visual, state) = resize_table(
            cx,
            MoonDataTableWidthPolicy::Preserve,
            &[140.0, 140.0, 70.0, 70.0],
        );
        for (shift, expected) in [
            (false, [140.0, 340.0, 410.0, 480.0]),
            (true, [160.0, 320.0, 400.0, 480.0]),
        ] {
            let position = visual.debug_bounds("probe:resize:b").unwrap().center();
            let modifiers = Modifiers {
                shift,
                ..Modifiers::none()
            };
            visual.simulate_event(gpui::MouseDownEvent {
                position,
                button: MouseButton::Left,
                modifiers,
                click_count: 2,
                first_mouse: false,
            });
            visual.simulate_event(gpui::MouseUpEvent {
                position,
                button: MouseButton::Left,
                modifiers,
                click_count: 2,
            });
            settle(&mut visual);
            assert_eq!(edges(&mut visual), expected);
            assert_eq!(cx.read(|cx| state.read(cx).selected_column), Some(1));
            assert_eq!(
                cx.read(|cx| state.read(cx).column_widths.len()),
                if shift { 0 } else { 3 }
            );
        }
    }
}

/// Catches a drag on the second press of a double-click resetting the just-saved widths.
#[gpui::test]
fn second_press_drag_does_not_click_or_reset_the_header(cx: &mut gpui::TestAppContext) {
    cx.update(crate::init);
    for palette in [MoonPalette::TERMINAL, MoonPalette::LIGHT] {
        cx.update(|cx| MoonTheme::global_mut(cx).palette = palette);
        let (mut visual, state) = resize_table(cx, MoonDataTableWidthPolicy::Preserve, &[]);
        let mut position = visual.debug_bounds("probe:resize:b").unwrap().center();
        let modifiers = Modifiers {
            shift: true,
            ..Modifiers::none()
        };
        visual.simulate_event(gpui::MouseDownEvent {
            position,
            button: MouseButton::Left,
            modifiers,
            click_count: 2,
            first_mouse: false,
        });
        position.x -= px(20.0);
        visual.simulate_mouse_move(position, MouseButton::Left, modifiers);
        settle(&mut visual);
        visual.simulate_event(gpui::MouseUpEvent {
            position,
            button: MouseButton::Left,
            modifiers,
            click_count: 2,
        });
        settle(&mut visual);
        assert_eq!(edges(&mut visual), [160.0, 300.0, 390.0, 480.0]);
        assert_eq!(cx.read(|cx| state.read(cx).selected_column), None);
    }
}

const OVERFLOWING_CELL_TEXT: &str = "12345678901234567890";
const ELEMENT_CELL_TOOLTIP: &str = "Full custom cell value";

/// Render an updatable custom caption at fitting and overflowing widths.
struct ElementOverflowHarness(gpui::SharedString);

impl gpui::Render for ElementOverflowHarness {
    /// Keep caption styling and widths fixed so a publication only changes the text.
    fn render(
        &mut self,
        _window: &mut gpui::Window,
        _cx: &mut gpui::Context<Self>,
    ) -> impl gpui::IntoElement {
        use gpui::{ParentElement as _, Styled as _};

        let caption = self.0.clone();
        div().size_full().child(
            MoonDataTable::new("element-overflow-test", 1, move |_, _, _| {
                let cell = || {
                    MoonDataCell::element(
                        div()
                            .h_full()
                            .w_full()
                            .min_w_0()
                            .truncate()
                            .child(caption.clone()),
                    )
                    .overflow_tooltip(caption.clone())
                };
                MoonDataRow::new([cell(), cell()])
            })
            .bounds(MoonRect::new(0.0, 0.0, 280.0, 120.0))
            .columns([col("narrow", 50.0).no_grow(), col("wide", 230.0).no_grow()])
            .width_policy(MoonDataTableWidthPolicy::Preserve),
        )
    }
}

/// Pin overflow-only hover, full-height content, and invalidation of a visible stale tooltip.
#[gpui::test]
fn custom_cells_keep_full_height_and_refresh_overflow_tooltips(cx: &mut gpui::TestAppContext) {
    use gpui::AppContext as _;

    const BEFORE: &str = "12345678901234567890";
    const AFTER: &str = "09876543210987654321";
    const BEFORE_POPUP: &str = "moon-table-cell-tooltip:12345678901234567890";
    const AFTER_POPUP: &str = "moon-table-cell-tooltip:09876543210987654321";
    cx.update(crate::init);
    for palette in [MoonPalette::TERMINAL, MoonPalette::LIGHT] {
        cx.update(|cx| MoonTheme::global_mut(cx).palette = palette);
        let clock = cx.background_executor.clone();
        let window = cx.add_window(|_, _| ElementOverflowHarness(BEFORE.into()));
        let root = cx
            .update_window(window.into(), |root, _, _| {
                root.clone().downcast::<ElementOverflowHarness>().unwrap()
            })
            .unwrap();
        let mut visual = gpui::VisualTestContext::from_window(window.into(), cx);
        settle(&mut visual);

        let cell = visual.debug_bounds("moon-table-cell-0-0").unwrap();
        let narrow = visual.debug_bounds("moon-table-cell-0-0-content").unwrap();
        let wide = visual.debug_bounds("moon-table-cell-0-1-content").unwrap();
        assert_eq!(narrow.size.height, cell.size.height);
        for (position, expected) in [(wide.center(), false), (narrow.center(), true)] {
            visual.simulate_mouse_move(position, None, Modifiers::none());
            settle(&mut visual);
            clock.advance_clock(Duration::from_millis(900));
            settle(&mut visual);
            assert_eq!(
                visual.debug_bounds(BEFORE_POPUP).is_some(),
                expected,
                "{palette:?}"
            );
        }

        visual.update(|_, cx| {
            root.update(cx, |harness, cx| {
                harness.0 = AFTER.into();
                cx.notify();
            })
        });
        settle(&mut visual);
        assert!(visual.debug_bounds(BEFORE_POPUP).is_none(), "{palette:?}");
        visual.simulate_mouse_move(narrow.center(), None, Modifiers::none());
        settle(&mut visual);
        clock.advance_clock(Duration::from_millis(900));
        settle(&mut visual);
        assert!(visual.debug_bounds(AFTER_POPUP).is_some(), "{palette:?}");
    }
}

/// Render the same value in narrow and wide right-aligned columns, plus a custom element.
struct CellOverflowHarness;

impl gpui::Render for CellOverflowHarness {
    /// Give the text cells different inner widths without automatic column expansion.
    fn render(
        &mut self,
        _window: &mut gpui::Window,
        _cx: &mut gpui::Context<Self>,
    ) -> impl gpui::IntoElement {
        use gpui::{InteractiveElement as _, ParentElement as _, Styled as _};

        div().size_full().child(
            MoonDataTable::new("cell-overflow-test", 1, |_, _, _| {
                MoonDataRow::new([
                    MoonDataCell::text(OVERFLOWING_CELL_TEXT),
                    MoonDataCell::text(OVERFLOWING_CELL_TEXT),
                    MoonDataCell::element(
                        div()
                            .debug_selector(|| "table-custom-caption".to_string())
                            .child("Custom"),
                    )
                    .tooltip(ELEMENT_CELL_TOOLTIP),
                ])
            })
            .bounds(MoonRect::new(0.0, 0.0, 340.0, 120.0))
            .columns([
                col("narrow", 50.0).no_grow().right(),
                col("wide", 190.0).no_grow().right(),
                col("element", 100.0).no_grow().right(),
            ])
            .width_policy(MoonDataTableWidthPolicy::Preserve),
        )
    }
}

/// Catches a content wrapper that shrink-wraps an element or loses the column's alignment.
#[gpui::test]
fn element_cell_content_spans_the_padded_column(cx: &mut gpui::TestAppContext) {
    cx.update(crate::init);
    for palette in [MoonPalette::TERMINAL, MoonPalette::LIGHT] {
        cx.update(|cx| MoonTheme::global_mut(cx).palette = palette);
        let window = cx.add_window(|_, _| CellOverflowHarness);
        let mut visual = gpui::VisualTestContext::from_window(window.into(), cx);
        settle(&mut visual);

        let cell = visual.debug_bounds("moon-table-cell-0-2").unwrap();
        let content = visual.debug_bounds("moon-table-cell-0-2-content").unwrap();
        let caption = visual.debug_bounds("table-custom-caption").unwrap();
        assert_eq!(content.left(), cell.left() + gpui::px(12.0), "{palette:?}");
        assert_eq!(content.right(), cell.right() - gpui::px(8.0), "{palette:?}");
        assert_eq!(caption.right(), content.right(), "{palette:?}");
    }
}

/// Catches left clipping of right-aligned values, overflow into neighbors, and attaching
/// a tooltip to every text cell or dropping the custom element's opt-in.
#[gpui::test]
fn only_overflowing_text_and_opted_in_elements_show_cell_tooltips(cx: &mut gpui::TestAppContext) {
    const TEXT_POPUP: &str = "moon-table-cell-tooltip:12345678901234567890";
    const ELEMENT_POPUP: &str = "moon-table-cell-tooltip:Full custom cell value";
    cx.update(crate::init);
    for palette in [MoonPalette::TERMINAL, MoonPalette::LIGHT] {
        cx.update(|cx| MoonTheme::global_mut(cx).palette = palette);
        let clock = cx.background_executor.clone();
        let window = cx.add_window(|_, _| CellOverflowHarness);
        let mut visual = gpui::VisualTestContext::from_window(window.into(), cx);
        settle(&mut visual);

        let narrow = visual.debug_bounds("moon-table-cell-0-0").unwrap();
        let wide = visual.debug_bounds("moon-table-cell-0-1").unwrap();
        let narrow_content = visual.debug_bounds("moon-table-cell-0-0-content").unwrap();
        let wide_content = visual.debug_bounds("moon-table-cell-0-1-content").unwrap();
        let element_content = visual.debug_bounds("moon-table-cell-0-2-content").unwrap();
        let custom_caption = visual.debug_bounds("table-custom-caption").unwrap();
        assert!(custom_caption.size.height < element_content.size.height);
        assert!((custom_caption.center().y - element_content.center().y).abs() <= gpui::px(0.5));
        assert_eq!(narrow_content.left(), narrow.left() + gpui::px(12.0));
        assert_eq!(narrow_content.right(), narrow.right() - gpui::px(8.0));
        assert!(narrow_content.right() <= wide.left());
        assert!(wide_content.left() > wide.left() + gpui::px(12.0));
        assert_eq!(wide_content.right(), wide.right() - gpui::px(8.0));
        assert!(visual.debug_bounds(TEXT_POPUP).is_none());

        visual.simulate_mouse_move(wide_content.center(), None, Modifiers::none());
        settle(&mut visual);
        clock.advance_clock(Duration::from_millis(900));
        settle(&mut visual);
        assert!(visual.debug_bounds(TEXT_POPUP).is_none(), "{palette:?}");

        visual.simulate_mouse_move(narrow_content.center(), None, Modifiers::none());
        settle(&mut visual);
        assert!(visual.debug_bounds(TEXT_POPUP).is_none(), "{palette:?}");
        clock.advance_clock(Duration::from_millis(900));
        settle(&mut visual);
        let popup = visual.debug_bounds(TEXT_POPUP).expect("full text tooltip");
        assert!(popup.bottom() > narrow.bottom(), "{popup:?} in {palette:?}");

        visual.simulate_mouse_move(element_content.center(), None, Modifiers::none());
        settle(&mut visual);
        clock.advance_clock(Duration::from_millis(900));
        settle(&mut visual);
        assert!(visual.debug_bounds(TEXT_POPUP).is_none(), "{palette:?}");
        assert!(visual.debug_bounds(ELEMENT_POPUP).is_some(), "{palette:?}");
    }
}

/// Record the table's shaped strings while retaining deterministic headless font metrics.
#[derive(Default)]
struct CellTextRecorder(std::sync::Mutex<Vec<String>>);

impl gpui::PlatformTextSystem for CellTextRecorder {
    /// Ignore font bytes just as GPUI's headless text system does.
    fn add_fonts(&self, fonts: Vec<std::borrow::Cow<'static, [u8]>>) -> gpui::Result<()> {
        gpui::NoopTextSystem.add_fonts(fonts)
    }

    /// Expose the headless font inventory.
    fn all_font_names(&self) -> Vec<String> {
        gpui::NoopTextSystem.all_font_names()
    }

    /// Resolve fonts to the headless font ID.
    fn font_id(&self, font: &gpui::Font) -> gpui::Result<gpui::FontId> {
        gpui::NoopTextSystem.font_id(font)
    }

    /// Use GPUI's deterministic headless font metrics.
    fn font_metrics(&self, font: gpui::FontId) -> gpui::FontMetrics {
        gpui::NoopTextSystem.font_metrics(font)
    }

    /// Use GPUI's headless glyph bounds.
    fn typographic_bounds(
        &self,
        font: gpui::FontId,
        glyph: gpui::GlyphId,
    ) -> gpui::Result<gpui::Bounds<f32>> {
        gpui::NoopTextSystem.typographic_bounds(font, glyph)
    }

    /// Use GPUI's headless glyph advance.
    fn advance(&self, font: gpui::FontId, glyph: gpui::GlyphId) -> gpui::Result<gpui::Size<f32>> {
        gpui::NoopTextSystem.advance(font, glyph)
    }

    /// Map characters to GPUI's headless glyph IDs.
    fn glyph_for_char(&self, font: gpui::FontId, ch: char) -> Option<gpui::GlyphId> {
        gpui::NoopTextSystem.glyph_for_char(font, ch)
    }

    /// Keep the renderer headless.
    fn glyph_raster_bounds(
        &self,
        params: &gpui::RenderGlyphParams,
    ) -> gpui::Result<gpui::Bounds<gpui::DevicePixels>> {
        gpui::NoopTextSystem.glyph_raster_bounds(params)
    }

    /// Delegate rasterization to GPUI's headless backend.
    fn rasterize_glyph(
        &self,
        params: &gpui::RenderGlyphParams,
        bounds: gpui::Bounds<gpui::DevicePixels>,
    ) -> gpui::Result<(gpui::Size<gpui::DevicePixels>, Vec<u8>)> {
        gpui::NoopTextSystem.rasterize_glyph(params, bounds)
    }

    /// Capture the string selected for shaping after GPUI applies text overflow.
    fn layout_line(
        &self,
        text: &str,
        size: gpui::Pixels,
        runs: &[gpui::FontRun],
    ) -> gpui::LineLayout {
        self.0.lock().unwrap().push(text.to_owned());
        gpui::NoopTextSystem.layout_line(text, size, runs)
    }

    /// Use GPUI's headless rendering mode.
    fn recommended_rendering_mode(
        &self,
        font: gpui::FontId,
        size: gpui::Pixels,
    ) -> gpui::TextRenderingMode {
        gpui::NoopTextSystem.recommended_rendering_mode(font, size)
    }
}

/// Catches removing text ellipsis or switching to a leading ellipsis in a right-aligned
/// column, either of which would hide the start of a long value.
#[test]
fn a_narrow_right_aligned_cell_shapes_its_prefix_and_a_trailing_ellipsis() {
    let recorder = std::sync::Arc::new(CellTextRecorder::default());
    let mut app = gpui::TestApp::with_text_system(recorder.clone());
    app.update(crate::init);
    let mut window = app.open_window(|_, _| CellOverflowHarness);
    window.draw();

    let shaped = recorder.0.lock().unwrap();
    assert!(
        shaped.iter().any(|text| {
            text.strip_suffix('\u{2026}').is_some_and(|prefix| {
                prefix.len() >= 3 && OVERFLOWING_CELL_TEXT.starts_with(prefix)
            })
        }),
        "the narrow cell must shape the leading digits and a trailing ellipsis: {shaped:?}"
    );
}

/// Catches dropping the resting resize mark from `data_table/header.rs:render_header` (issue
/// #1144: traders could not find a column divider without hunting for it blind), letting it
/// cover the column title (also when a long title sits in a minimum-width column), or losing its
/// full-height hover form. Runs in dark, light and Graphite.
#[gpui::test]
fn every_resizable_column_shows_a_resting_mark_that_grows_on_hover(cx: &mut gpui::TestAppContext) {
    cx.update(crate::init);
    for palette in [
        MoonPalette::TERMINAL,
        MoonPalette::LIGHT,
        MoonPalette::GRAPHITE,
    ] {
        cx.update(|cx| MoonTheme::global_mut(cx).palette = palette);
        let (rest_w, hover_w) = cx.update(|cx| {
            let tokens = MoonTheme::active_tokens(cx);
            (gpui::px(tokens.ui(1.0)), gpui::px(tokens.ui(2.0)))
        });
        let window = cx.add_window(|_, _| HeaderEdgeHarness);
        let mut visual = gpui::VisualTestContext::from_window(window.into(), cx);
        settle(&mut visual);

        for key in HEADER_EDGE_KEYS {
            let strip = header_probe(&mut visual, "resize", key);
            let mark = header_probe(&mut visual, "resize-mark", key);
            let title = header_probe(&mut visual, "header-title", key);

            assert_eq!(
                mark.size.width, rest_w,
                "{key} resting width in {palette:?}"
            );
            assert!(
                (mark.size.height - strip.size.height * 0.5).abs() < gpui::px(0.5),
                "{key} resting mark must be half the header height in {palette:?}: {mark:?} in {strip:?}"
            );
            assert!(
                (mark.center().x - strip.center().x).abs() < gpui::px(0.5)
                    && (mark.center().y - strip.center().y).abs() < gpui::px(0.5),
                "{key} resting mark must be centred in its strip in {palette:?}"
            );
            assert!(
                mark.left() >= title.right(),
                "{key} mark must not overlap the title in {palette:?}: {mark:?} vs {title:?}"
            );
        }

        let last = HEADER_EDGE_KEYS[2];
        let strip = header_probe(&mut visual, "resize", last);
        visual.simulate_mouse_move(strip.center(), None, Modifiers::none());
        settle(&mut visual);
        let hovered = header_probe(&mut visual, "resize-mark", last);
        assert_eq!(hovered.size.width, hover_w, "hover width in {palette:?}");
        assert_eq!(
            hovered.size.height, strip.size.height,
            "hovered mark must span the full header in {palette:?}"
        );
    }
}

/// Catches a single opacity for the resting mark: the muted ink must be denser on the near-black
/// dark header to read at all, and lighter on Graphite and light headers so it stays quieter than
/// the titles.
#[test]
fn resize_mark_alpha_is_denser_only_on_the_near_black_header() {
    use super::header::resize_mark_alpha;
    assert_eq!(resize_mark_alpha(MoonPalette::TERMINAL.table_head), 0.75);
    assert_eq!(resize_mark_alpha(MoonPalette::GRAPHITE.table_head), 0.55);
    assert_eq!(resize_mark_alpha(MoonPalette::LIGHT.table_head), 0.55);
}

// ---- Theme skin: what the header and a hovered row paint ----

use super::facet_row_hover;
use crate::moon::{MoonSkin, MoonTableStyle, MoonThemeTokens, rgba_from};

/// Theme tokens for `palette` drawn with `skin`, at the default scale.
fn skin_tokens(palette: MoonPalette, skin: MoonSkin) -> MoonThemeTokens {
    MoonThemeTokens {
        palette,
        skin,
        ..MoonThemeTokens::default()
    }
}

/// Catches `table.rs:MoonTableStyle::header_facet` or `data_table.rs:facet_row_hover` ignoring
/// the skin: every flat theme's table would lose its header fill and its opaque `table_hover`
/// row, which the render keeps only while these answer `None`.
#[test]
fn a_flat_table_keeps_its_header_fill_and_theme_row_hover() {
    for palette in [
        MoonPalette::TERMINAL,
        MoonPalette::LIGHT,
        MoonPalette::GRAPHITE,
        MoonPalette::OBSIDIAN,
    ] {
        let tokens = skin_tokens(palette, MoonSkin::Flat);
        assert_eq!(
            MoonTableStyle::for_palette(palette).header_facet(palette, &tokens),
            None
        );
        assert_eq!(facet_row_hover(&tokens), None);
    }
}

/// Catches `table.rs:MoonTableStyle::header_facet` keeping the palette's header fill or its
/// solid separator under the Facet skin, and `data_table.rs:facet_row_hover` keeping an opaque
/// hover: the table would sit on its panel as a flat block that hides the slab under it.
#[test]
fn a_faceted_table_drops_the_header_fill_and_hovers_with_a_wash() {
    let p = MoonPalette::OBSIDIAN;
    let tokens = skin_tokens(p, MoonSkin::Facet);

    // The route `MoonDataTable::render` takes: a style built for the terminal palette, themed.
    let style = MoonTableStyle::default().themed(p);
    let header = style
        .header_facet(p, &tokens)
        .expect("the Facet skin resolves a header facet");
    assert_eq!(header.fill, None, "the header paints no fill of its own");
    assert_eq!(header.separator, rgba_from(p.overlay, 0.07));

    assert_eq!(facet_row_hover(&tokens), Some(rgba_from(p.overlay, 0.04)));
}

/// Catches `table.rs:MoonTableStyle::header_facet` discarding a colour the caller chose: a
/// table styled with its own header fill or separator would silently lose it under one theme.
#[test]
fn a_faceted_table_keeps_a_header_colour_the_caller_chose() {
    let p = MoonPalette::OBSIDIAN;
    let tokens = skin_tokens(p, MoonSkin::Facet);
    const OWN_FILL: u32 = 0x123456;
    const OWN_SEPARATOR: u32 = 0x654321;

    let own_fill = MoonTableStyle {
        header_bg: OWN_FILL,
        ..MoonTableStyle::for_palette(p)
    };
    let header = own_fill
        .header_facet(p, &tokens)
        .expect("the Facet skin resolves a header facet");
    assert_eq!(header.fill, Some(rgba_from(OWN_FILL, 1.0)));
    assert_eq!(header.separator, rgba_from(p.overlay, 0.07));

    let own_separator = MoonTableStyle {
        header_separator: OWN_SEPARATOR,
        header_separator_alpha: 0.5,
        ..MoonTableStyle::for_palette(p)
    };
    let header = own_separator
        .header_facet(p, &tokens)
        .expect("the Facet skin resolves a header facet");
    assert_eq!(header.fill, None);
    assert_eq!(header.separator, rgba_from(OWN_SEPARATOR, 0.5));
}
