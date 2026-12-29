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
    pub(super) moved: bool,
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
            column.user_sized = true;
        }
        let (left, rest) = columns.split_at_mut(self.index);
        let (dragged, right) = rest.split_first_mut().expect("pressed a visible divider");
        let room = available - left.iter().map(|c| c.width).sum::<f32>();
        let requested = dragged.width + snap(f32::from(x - self.start_x));
        // Fit can only move as far as the remaining columns' minimums allow. Preserve
        // pushes them into scrollable overflow instead.
        let start = dragged.width;
        dragged.width = requested.max(start.min(MIN_COLUMN_WIDTH));
        if policy == MoonDataTableWidthPolicy::Fit && dragged.width > start {
            // A previous drag may have put a column below its Fit minimum. A one-pixel
            // nudge of its neighbour must never force it back up to that minimum.
            let floors: Vec<_> = right.iter().map(|c| snap(c.floor()).min(c.width)).collect();
            let limit = room - floors.iter().sum::<f32>();
            dragged.width = dragged.width.min(start.max(limit));
            let available = room - dragged.width;
            if right.iter().map(|c| c.width).sum::<f32>() > available {
                column_layout::downscale_columns_to_available(right, available, &floors, snap);
                for column in right {
                    column.width = snap(column.width);
                }
            }
        } else {
            column_layout::auto_width_columns(right, room - dragged.width, policy, snap);
        }
        columns
    }
}

impl MoonDataTableState {
    /// Save the rendered widths of `columns` together, leaving hidden preferences untouched.
    fn retain_widths(&mut self, columns: Vec<MoonDataTableColumn>) {
        for column in columns {
            self.column_widths
                .insert(column.key.to_string(), column.width);
        }
    }

    /// Refill the `available` space in `window` after pulling the last eligible divider inward.
    /// Save the resulting widths so the next gesture starts from the same edges.
    fn end_resize(&mut self, available: f32, window: &Window) {
        if let Some(resize) = self.resize.take()
            && resize.moved
            && resize.columns[resize.index + 1..].iter().all(|c| c.no_grow)
        {
            let mut columns = column_layout::ordered_columns(resize.columns.as_ref().clone(), self);
            column_layout::auto_width_columns(
                &mut columns,
                available,
                MoonDataTableWidthPolicy::Preserve,
                |width| f32::from(window.pixel_snap(px(width))),
            );
            self.retain_widths(columns);
        }
    }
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
                        if !resize.moved && event.position.x == resize.start_x {
                            return;
                        }
                        resize.moved = true;
                        let columns = resize.widths(event.position.x, available, policy, window);
                        state.retain_widths(columns);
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
                        suppress_click = state.resize.as_ref().is_some_and(|resize| resize.moved);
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
