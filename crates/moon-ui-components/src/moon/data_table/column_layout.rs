//! Deterministic column ordering and width fitting for [`super::MoonDataTable`].

use std::collections::HashMap;

use super::{MoonDataTableColumn, MoonDataTableState, MoonDataTableWidthPolicy};

/// Resolve retained order, fixed-left precedence, and user widths for rendering.
///
/// Args:
///     columns: Current caller-provided column descriptors in source order.
///     state: Retained table state containing drag order and resized widths.
///
/// Returns:
///     Render-ordered descriptors suitable for width fitting and cell permutation.
pub(super) fn ordered_columns(
    columns: Vec<MoonDataTableColumn>,
    state: &MoonDataTableState,
) -> Vec<MoonDataTableColumn> {
    let mut ordered = if state.column_order.is_empty() {
        columns
    } else {
        let mut by_key = columns
            .iter()
            .cloned()
            .map(|column| (column.key.to_string(), column))
            .collect::<HashMap<_, _>>();
        let mut ordered = Vec::new();
        for key in &state.column_order {
            if let Some(column) = by_key.remove(key.as_ref()) {
                ordered.push(column);
            }
        }
        for column in columns {
            if by_key.remove(column.key.as_ref()).is_some() {
                ordered.push(column);
            }
        }
        ordered
    };

    ordered.sort_by_key(|column| !column.fixed_left);
    ordered
        .into_iter()
        .map(|mut column| {
            if let Some(width) = state.column_widths.get(column.key.as_ref()) {
                column.width = *width;
                column.user_sized = true;
            }
            column
        })
        .collect()
}

/// Select the columns that share spare width in a row or the suffix of a drag.
fn growth_group(columns: &[MoonDataTableColumn]) -> impl Fn(&MoonDataTableColumn) -> bool + use<> {
    let untouched = columns.iter().any(|c| !c.no_grow && !c.user_sized);
    let fillers = columns.iter().any(|c| !c.no_grow && c.fill);
    move |c| {
        !c.no_grow
            && if untouched {
                !c.user_sized
            } else {
                !fillers || c.fill
            }
    }
}

/// Size the ordered render copies in `columns` to the space `available` after the row
/// header or a dragged divider. Apply `width_policy` only when the columns overflow.
/// `snap` rounds logical widths to the window's device pixels, as GPUI does for fixed lengths.
pub(super) fn auto_width_columns(
    columns: &mut [MoonDataTableColumn],
    available: f32,
    width_policy: MoonDataTableWidthPolicy,
    snap: impl Fn(f32) -> f32,
) {
    // The viewport is unmeasured on the first frame.
    if available <= 0.0 {
        return;
    }
    let total: f32 = columns.iter().map(|column| column.width).sum();
    if total > available {
        if width_policy == MoonDataTableWidthPolicy::Fit {
            let floors: Vec<_> = columns.iter().map(MoonDataTableColumn::floor).collect();
            downscale_columns_to_available(columns, available, &floors, snap);
        }
        return;
    }

    let grows = growth_group(columns);
    let fixed: f32 = columns
        .iter()
        .filter(|c| !grows(c))
        .map(|c| snap(c.width))
        .sum();
    let weight: f32 = columns.iter().filter(|c| grows(c)).map(|c| c.width).sum();
    // At a different display scale, rounding saved widths can consume all the spare
    // space. Keep the remaining columns at their base widths instead of shrinking them.
    if weight <= 0.0 || snap(available - fixed) < snap(weight) {
        return;
    }

    // Rounding each width independently can leave a strip or create a scrollbar. Round
    // successive edges instead so the last growable column closes the remaining space.
    let mut used = 0.0;
    let mut edge = 0.0;
    for column in columns {
        if !grows(column) {
            column.width = snap(column.width);
            continue;
        }
        used += column.width;
        let next = snap((available - fixed) * (used / weight));
        column.width = next - edge;
        edge = next;
    }
}

/// Give back space to a widening divider from its visible `right` suffix.
/// Fillers absorb the deficit when they own the spare space. Otherwise only Fit
/// shrinks neighbours. Preserve scrolls, as does any deficit beyond the floors.
pub(super) fn shrink_after_divider(
    right: &mut [MoonDataTableColumn],
    available: f32,
    policy: MoonDataTableWidthPolicy,
    snap: impl Fn(f32) -> f32 + Copy,
) {
    let grows = growth_group(right);
    let filler_only =
        right.iter().any(|c| grows(c) && c.fill) && !right.iter().any(|c| grows(c) && !c.fill);
    if !filler_only && policy == MoonDataTableWidthPolicy::Preserve {
        return;
    }
    // A neighbour already narrower than its Fit minimum must never jump up to it.
    let floors: Vec<_> = right
        .iter()
        .map(|c| {
            if filler_only && !grows(c) {
                c.width
            } else {
                let floor = match policy {
                    MoonDataTableWidthPolicy::Fit => c.floor(),
                    MoonDataTableWidthPolicy::Preserve => super::MIN_COLUMN_WIDTH,
                };
                snap(floor).min(c.width)
            }
        })
        .collect();
    downscale_columns_to_available(right, available, &floors, snap);
    for column in right {
        column.width = snap(column.width);
    }
}

/// Proportionally shrink render-only columns with a water-fill minimum.
///
/// Each minimum comes from [`MoonDataTableColumn::floor`], capped at the starting width
/// while dragging a neighbour. Columns that would fall below
/// their minimum pin there and redistribute the remaining deficit; if even all minimums overflow,
/// the horizontal scroller owns the remainder.
///
/// Args:
///     columns: Render-only columns to resize.
///     available: Width available after the optional row header.
///     floors: One minimum per column in display order.
///     snap: The window's device-pixel rounding function.
fn downscale_columns_to_available(
    columns: &mut [MoonDataTableColumn],
    available: f32,
    floors: &[f32],
    snap: impl Fn(f32) -> f32,
) {
    let n = columns.len();
    if n == 0 {
        return;
    }
    if available <= floors.iter().sum::<f32>() {
        for (column, floor) in columns.iter_mut().zip(floors) {
            column.width = *floor;
        }
        return;
    }
    let mut pinned = vec![false; n];
    let mut scale = 1.0_f32;
    // Each pass either pins at least one new column or finalizes the scale, so at most `n + 1`
    // passes are required.
    for _ in 0..=n {
        let pinned_sum: f32 = floors
            .iter()
            .zip(&pinned)
            .filter(|(_, p)| **p)
            .map(|(floor, _)| *floor)
            .sum();
        let flex_base: f32 = columns
            .iter()
            .zip(&pinned)
            .filter(|(_, p)| !**p)
            .map(|(c, _)| c.width)
            .sum();
        if flex_base <= 0.0 {
            scale = 1.0;
            break;
        }
        scale = ((available - pinned_sum) / flex_base).max(0.0);
        let mut changed = false;
        for ((column, pin), floor) in columns.iter().zip(pinned.iter_mut()).zip(floors) {
            if !*pin && column.width * scale < *floor {
                *pin = true;
                changed = true;
            }
        }
        if !changed {
            break;
        }
    }
    for ((column, pin), floor) in columns.iter_mut().zip(&pinned).zip(floors) {
        column.width = if *pin {
            *floor
        } else {
            (column.width * scale).max(*floor)
        };
    }
    // Preserve independently rounded Fit widths when they already close. Otherwise
    // round edges now so the first move cannot shift the entire rounding error to the right.
    let drawn: f32 = columns.iter().map(|c| snap(c.width)).sum();
    if snap(drawn) != snap(available) {
        let mut edge = 0.0;
        for column in columns {
            let start = snap(edge);
            edge += column.width;
            column.width = snap(edge) - start;
        }
    }
}
