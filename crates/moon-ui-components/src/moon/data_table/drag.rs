//! Pointer tracking for divider resizing and the drag payload for column movement.

use std::rc::Rc;

use gpui::{
    Context, Empty, Entity, EntityId, IntoElement, MouseButton, MouseMoveEvent, MouseUpEvent,
    Pixels, Render, SharedString, Styled as _, Window, canvas, px,
};

use super::{
    MIN_COLUMN_WIDTH, MoonDataTableColumn, MoonDataTableState, MoonDataTableWidthPolicy,
    column_layout,
};

/// Visible widths at mouse-down. Recompute from this snapshot on every move so reversing
/// direction also reverses the space distributed to the right of the divider.
pub(super) struct ColumnResize {
    pub(super) columns: Rc<Vec<MoonDataTableColumn>>,
    pub(super) index: usize,
    pub(super) start_x: Pixels,
    /// Keep the drawn widths even if a consumer removes a filler's saved width.
    pub(super) drawn: Option<Vec<MoonDataTableColumn>>,
}

impl ColumnResize {
    /// Return the visible columns for pointer position `x` in the active `window`.
    /// Keep the prefix fixed and apply `policy` to the remaining part of `available`.
    ///
    /// Panics if the pressed index is outside the snapshot that supplied the handle.
    fn widths(
        &self,
        x: Pixels,
        available: f32,
        policy: MoonDataTableWidthPolicy,
        window: &Window,
    ) -> Vec<MoonDataTableColumn> {
        let snap = |value| f32::from(window.pixel_snap(px(value)));
        let mut columns = self.columns.as_ref().clone();
        for column in &mut columns {
            column.width = snap(column.width);
        }
        let dragged = &columns[self.index];
        let requested = dragged.width + snap(f32::from(x - self.start_x));
        let overflowing = snap(columns.iter().map(|c| c.width).sum()) > snap(available);
        let floor = if policy == MoonDataTableWidthPolicy::Fit && overflowing {
            snap(dragged.floor())
        } else {
            MIN_COLUMN_WIDTH
        };
        let width = requested.max(dragged.width.min(floor));
        resize_column(&mut columns, self.index, width, available, policy, snap);
        columns
    }
}

/// Apply an absolute width to a displayed column and distribute the remaining
/// viewport only to its right. A table already scrolling has no surplus to reclaim.
/// Panics if `index` is outside the visible columns.
fn resize_column(
    columns: &mut [MoonDataTableColumn],
    index: usize,
    width: f32,
    available: f32,
    policy: MoonDataTableWidthPolicy,
    snap: impl Fn(f32) -> f32 + Copy,
) {
    let (prefix, right) = columns.split_at_mut(index + 1);
    let start = snap(prefix[index].width);
    prefix[index].width = width;
    let remaining = snap(available - prefix.iter().map(|c| snap(c.width)).sum::<f32>());
    let total = snap(right.iter().map(|c| snap(c.width)).sum());
    if remaining > total {
        column_layout::auto_width_columns(right, remaining, policy, snap);
    } else if remaining < total && snap(remaining + width - start) >= total {
        column_layout::shrink_after_divider(right, remaining, policy, snap);
    }
}

/// A scroll range created by a drag, tied to the visible columns and available width.
pub(super) struct ResizeOverflow {
    available: f32,
    /// The minimum at the press can differ from a minimum derived from the new width.
    widths: Vec<(SharedString, f32, f32)>,
}

/// One caller edit. Retain the prior preference for fitting the initial row.
struct WidthChange {
    key: String,
    previous: Option<f32>,
    width: f32,
}

/// Caller edits since the last drag, at most one per column.
#[derive(Default)]
pub(super) struct WidthEdits {
    viewport: f32,
    changes: Vec<WidthChange>,
}

impl WidthEdits {
    /// Record successive changes against the first preference for each key.
    pub(super) fn set(&mut self, viewport: f32, key: String, previous: Option<f32>, width: f32) {
        self.viewport = viewport;
        if let Some(change) = self.changes.iter_mut().find(|c| c.key == key) {
            if Some(change.width) != previous {
                change.previous = previous;
            }
            change.width = width;
        } else {
            self.changes.push(WidthChange {
                key,
                previous,
                width,
            });
        }
    }
}

impl MoonDataTableState {
    /// Return the ordered render columns for `source` in the available viewport.
    /// Apply explicitly set widths to the same starting layout as a drag, then
    /// refit the result if the window has changed size since the last edit.
    pub(super) fn layout_columns(
        &self,
        source: Vec<MoonDataTableColumn>,
        available: f32,
        policy: MoonDataTableWidthPolicy,
        window: &Window,
    ) -> Vec<MoonDataTableColumn> {
        let snap = |value| f32::from(window.pixel_snap(px(value)));
        // Keep the declared width only when the first edit replaced an automatic size.
        let changes = self
            .width_edits
            .changes
            .iter()
            .filter(|change| self.column_widths.get(&change.key) == Some(&change.width))
            .filter_map(|change| {
                let initial = source
                    .iter()
                    .find(|c| c.key.as_ref() == change.key.as_str())?;
                Some((
                    change,
                    change.previous.unwrap_or(initial.width),
                    change.previous.is_some() || initial.user_sized,
                ))
            })
            .collect::<Vec<_>>();
        let mut columns = column_layout::ordered_columns(source, self);
        if let Some(drawn) = self.resize.as_ref().and_then(|r| r.drawn.as_ref())
            && columns
                .iter()
                .map(|c| &c.key)
                .eq(drawn.iter().map(|c| &c.key))
        {
            for (column, measured) in columns.iter_mut().zip(drawn) {
                // A caller may raise a retained width to its content floor for
                // this draw, or discard the filler preference altogether.
                if !column.user_sized {
                    column.width = measured.width;
                }
            }
            return columns;
        }

        let mut edits = Vec::new();
        if columns.last().is_some_and(|c| c.fill && !c.no_grow) {
            for (change, previous, saved) in changes {
                if let Some(index) = columns
                    .iter()
                    .position(|c| c.key.as_ref() == change.key.as_str())
                {
                    edits.push((index, change.width));
                    columns[index].width = previous;
                    columns[index].user_sized = saved;
                }
            }
        }
        let original = if edits.is_empty() {
            available
        } else {
            available + (self.width_edits.viewport - self.viewport_width)
        };
        if let Some(overflow) = &self.resize_overflow
            && snap(overflow.available) == snap(original)
            && columns.len() == overflow.widths.len()
            && columns
                .iter()
                .zip(&overflow.widths)
                .all(|(c, (key, width, minimum))| {
                    c.user_sized
                        && c.key == *key
                        && c.width == *width
                        && (c.min_width == *minimum || snap(c.floor()) <= c.width)
                })
        {
            // Some callers raise the Fit minimum to the last saved width to keep
            // scrollable columns open. Keep the original inward travel on a new press.
            for (column, (_, width, minimum)) in columns.iter_mut().zip(&overflow.widths) {
                if snap(column.min_width) == *width && *minimum < column.min_width {
                    column.min_width = *minimum;
                }
            }
        } else {
            column_layout::auto_width_columns(&mut columns, original, policy, snap);
        }
        for (index, width) in edits {
            columns[index].user_sized = true;
            resize_column(&mut columns, index, snap(width), original, policy, snap);
            if index + 1 == columns.len() {
                let prefix = columns[..index].iter().map(|c| snap(c.width)).sum::<f32>();
                columns[index].width = columns[index].width.max(snap(original - prefix));
            }
        }
        if snap(original) != snap(available) {
            column_layout::auto_width_columns(&mut columns, available, policy, snap);
        }
        // Restore only the handle's inward travel, after Fit has sized the row.
        if !self.restored_floors.is_empty()
            && policy == MoonDataTableWidthPolicy::Fit
            && columns.iter().map(|c| c.width).sum::<f32>() > available
        {
            for column in &mut columns {
                if let Some(&(saved, minimum)) = self.restored_floors.get(&column.key)
                    && column.user_sized
                    && column.width == saved
                    && column.min_width == saved
                {
                    column.min_width = minimum;
                }
            }
        }
        columns
    }

    /// Refill the `available` space in `window` after pulling the last eligible divider inward.
    /// Save the resulting widths so the next gesture starts from the same edges.
    fn end_resize(&mut self, available: f32, window: &Window) {
        let Some(resize) = self.resize.take() else {
            return;
        };
        let Some(mut columns) = resize.drawn else {
            return;
        };
        let snap = |width| f32::from(window.pixel_snap(px(width)));
        self.width_edits = WidthEdits::default();
        self.restored_floors.clear();
        self.resize_overflow = (snap(columns.iter().map(|c| c.width).sum()) > snap(available))
            .then(|| ResizeOverflow {
                available,
                widths: columns
                    .iter()
                    .map(|c| (c.key.clone(), c.width, c.min_width))
                    .collect(),
            });
        if columns[resize.index + 1..].iter().all(|c| c.no_grow) {
            for column in &mut columns {
                column.user_sized = true;
            }
            column_layout::auto_width_columns(
                &mut columns,
                available,
                MoonDataTableWidthPolicy::Preserve,
                snap,
            );
            self.column_widths.extend(retained_widths(&columns));
        }
    }
}

/// Yield the widths to save for the visible columns, leaving hidden preferences untouched.
fn retained_widths(columns: &[MoonDataTableColumn]) -> impl Iterator<Item = (String, f32)> {
    columns
        .iter()
        .map(|column| (column.key.to_string(), column.width))
}

/// Return an invisible listener that resizes `state` within `available` using `policy`.
/// Listen across the window, including outside the thin handle. GPUI drag-and-drop
/// starts after a movement threshold and misses the first move and one-pixel drags.
pub(super) fn resize_events(
    state: &Entity<MoonDataTableState>,
    available: f32,
    policy: MoonDataTableWidthPolicy,
) -> impl IntoElement {
    let moved = state.clone();
    let released = state.clone();
    canvas(
        |_, _, _| (),
        move |_, _, window, cx| {
            if moved.read(cx).resize.is_some() {
                window.set_window_cursor_style(gpui::CursorStyle::ResizeColumn);
            }
            window.on_mouse_event(move |event: &MouseMoveEvent, phase, window, cx| {
                if moved.read(cx).resize.is_none() {
                    return;
                }
                if phase.bubble() {
                    // The parent header also saw the press. Do not start a reorder.
                    cx.stop_propagation();
                    return;
                }
                moved.update(cx, |state, cx| {
                    if !event.dragging() {
                        // A release outside the window can be missed.
                        state.end_resize(available, window);
                    } else if let Some(resize) = &mut state.resize {
                        if resize.drawn.is_none() && event.position.x == resize.start_x {
                            return;
                        }
                        let columns = resize.widths(event.position.x, available, policy, window);
                        state.column_widths.extend(retained_widths(&columns));
                        resize.drawn = Some(columns);
                    }
                    cx.notify();
                });
            });
            let mut suppress_click = false;
            window.on_mouse_event(move |event: &MouseUpEvent, phase, window, cx| {
                if phase.bubble() && suppress_click {
                    // Capture has cleared GPUI's pending presses. Suppress the ensuing
                    // click, including a double-click reset, only after an actual drag.
                    cx.stop_propagation();
                    return;
                }
                suppress_click = false;
                if phase.capture()
                    && event.button == MouseButton::Left
                    && released.read(cx).resize.is_some()
                {
                    released.update(cx, |state, cx| {
                        suppress_click = state
                            .resize
                            .as_ref()
                            .is_some_and(|resize| resize.drawn.is_some());
                        state.end_resize(available, window);
                        cx.notify();
                    });
                }
            });
        },
    )
    .absolute()
    .size_0()
}

/// Identifies the retained table state and column participating in a move drag.
#[derive(Clone, Debug)]
pub(super) struct MoonDataColumnDrag {
    pub(super) state_id: EntityId,
    pub(super) key: SharedString,
}

impl Render for MoonDataColumnDrag {
    /// Render no visual content because the payload exists only for GPUI drag routing.
    fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
        Empty
    }
}
