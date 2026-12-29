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
        let (left, rest) = columns.split_at_mut(self.index);
        let (dragged, right) = rest.split_first_mut().expect("pressed a visible divider");
        let room = available - left.iter().map(|c| c.width).sum::<f32>();
        let requested = dragged.width + snap(f32::from(x - self.start_x));
        let start = dragged.width;
        let total = right.iter().map(|c| c.width).sum::<f32>();
        let floor = if policy == MoonDataTableWidthPolicy::Fit && snap(start + total) > snap(room) {
            snap(dragged.floor())
        } else {
            MIN_COLUMN_WIDTH
        };
        dragged.width = requested.max(start.min(floor));
        let remaining = snap(room - dragged.width);
        if remaining > snap(total) {
            column_layout::auto_width_columns(right, remaining, policy, snap);
        } else if dragged.width > start && remaining < snap(total) {
            // Only give back this move's deficit. An existing scroll range must not shrink
            // the suffix further on the first pixel of a new drag.
            let target = remaining.max(snap(total - (dragged.width - start)));
            column_layout::shrink_after_divider(right, target, policy, snap);
        }
        columns
    }
}

/// A manual edit takes precedence over ordinary Fit at the current viewport.
pub(super) enum WidthEdit {
    /// Intentional horizontal overflow, valid only for the layout just released.
    Overflow(Vec<(SharedString, f32, f32)>),
    /// A caller resized one visible column after the viewport was measured.
    Set(String, f32),
}

impl MoonDataTableState {
    /// Resolve render widths for the given viewport without writing preferences.
    /// Active gestures have already resolved their suffix from the press snapshot.
    pub(super) fn layout_columns(
        &self,
        columns: &mut [MoonDataTableColumn],
        available: f32,
        policy: MoonDataTableWidthPolicy,
        window: &Window,
    ) {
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
            return;
        }
        if let Some(WidthEdit::Overflow(widths)) = &self.width_edit
            && columns
                .iter()
                .map(|c| (&c.key, c.width, c.min_width))
                .eq(widths.iter().map(|(key, width, min)| (key, *width, *min)))
        {
            return;
        }
        // After a drag the saved filler includes the entire surplus. A caller widening
        // a neighbour can take that space back without rescaling the prefix.
        if let Some(WidthEdit::Set(key, width)) = &self.width_edit
            && columns.last().is_some_and(|c| c.fill && !c.no_grow)
            && columns.iter().all(|c| c.user_sized || c.fill || c.no_grow)
            && let Some(index) = columns
                .iter()
                .position(|c| c.key.as_ref() == key.as_str() && c.width == *width)
            && index + 1 < columns.len()
            && columns.iter().map(|c| c.width).sum::<f32>() > available
        {
            let (prefix, right) = columns.split_at_mut(index + 1);
            let remaining = available - prefix.iter().map(|c| snap(c.width)).sum::<f32>();
            column_layout::shrink_after_divider(right, remaining, policy, snap);
            return;
        }
        column_layout::auto_width_columns(columns, available, policy, snap);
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
                WidthEdit::Overflow(
                    columns
                        .iter()
                        .map(|c| (c.key.clone(), c.width, c.min_width))
                        .collect(),
                )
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
