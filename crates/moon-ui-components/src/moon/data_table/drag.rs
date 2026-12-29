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

/// A manual edit takes precedence over ordinary Fit at the current viewport.
pub(super) enum WidthEdit {
    /// Intentional horizontal overflow, valid only for the layout just released.
    Overflow {
        available: f32,
        widths: Vec<(SharedString, f32)>,
    },
    /// Reconstruct the layout before the edit so Fit uses the drawn prefix.
    Set {
        key: String,
        width: f32,
        previous: Option<f32>,
    },
}

impl MoonDataTableState {
    /// Return the ordered render columns for `source` in the available viewport
    /// using the given policy and window's pixel grid without writing preferences.
    /// Active gestures have already resolved their suffix from the press snapshot.
    pub(super) fn layout_columns(
        &self,
        source: Vec<MoonDataTableColumn>,
        available: f32,
        policy: MoonDataTableWidthPolicy,
        window: &Window,
    ) -> Vec<MoonDataTableColumn> {
        let edit = match &self.width_edit {
            Some(WidthEdit::Set {
                key,
                width,
                previous,
            }) if self.column_widths.get(key) == Some(width) => source
                .iter()
                .find(|c| c.key.as_ref() == key.as_str())
                .map(|c| {
                    (
                        c.key.clone(),
                        *width,
                        previous.unwrap_or(c.width),
                        previous.is_some() || c.user_sized,
                    )
                }),
            _ => None,
        };
        let mut columns = column_layout::ordered_columns(source, self);
        let snap = |value| f32::from(window.pixel_snap(px(value)));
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
        if let Some(WidthEdit::Overflow {
            available: room,
            widths,
        }) = &self.width_edit
            && snap(*room) == snap(available)
            && columns.len() == widths.len()
            && columns.iter().zip(widths).all(|(c, (key, width))| {
                c.user_sized && c.key == *key && c.width == *width && snap(c.floor()) <= c.width
            })
        {
            return columns;
        }
        if let Some((key, width, previous, saved)) = edit
            && columns.last().is_some_and(|c| c.fill && !c.no_grow)
            && let Some(index) = columns.iter().position(|c| c.key == key)
        {
            // Replaying the layout that preceded this setter preserves Fit rounding,
            // untouched columns to the left, and any pre-existing scroll range.
            columns[index].width = previous;
            columns[index].user_sized = saved;
            column_layout::auto_width_columns(&mut columns, available, policy, snap);
            columns[index].user_sized = true;
            resize_column(&mut columns, index, snap(width), available, policy, snap);
            if index + 1 == columns.len() {
                let prefix = columns[..index].iter().map(|c| snap(c.width)).sum::<f32>();
                columns[index].width = columns[index].width.max(snap(available - prefix));
            }
        } else {
            column_layout::auto_width_columns(&mut columns, available, policy, snap);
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
        self.width_edit =
            (snap(columns.iter().map(|c| c.width).sum()) > snap(available)).then(|| {
                WidthEdit::Overflow {
                    available,
                    widths: columns.iter().map(|c| (c.key.clone(), c.width)).collect(),
                }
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
