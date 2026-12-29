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
    /// Resize from the grabbed point, keeping the prefix fixed and fitting only the suffix.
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
        let width = match policy {
            MoonDataTableWidthPolicy::Preserve => requested,
            MoonDataTableWidthPolicy::Fit => {
                let minimum: f32 = right.iter().map(MoonDataTableColumn::floor).sum();
                requested.min(dragged.width.max(room - minimum))
            }
        };
        dragged.width = width.max(MIN_COLUMN_WIDTH);
        column_layout::auto_width_columns(right, room - dragged.width, policy, snap);
        // Fit can return fractional widths. Store the same pixel boundaries that
        // the next press will see, even when two cells share an odd pixel.
        let mut edge = 0.0;
        for column in right {
            let start = snap(edge);
            edge += column.width;
            column.width = snap(edge) - start;
        }
        columns
    }
}

impl MoonDataTableState {
    /// Save visible widths together, leaving hidden column preferences untouched.
    fn retain_widths(&mut self, columns: Vec<MoonDataTableColumn>) {
        for column in columns {
            self.column_widths
                .insert(column.key.to_string(), column.width);
        }
    }

    /// Restore normal growth after the last eligible divider was pulled inward.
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
                if !phase.capture() || moved.read(cx).resize.is_none() {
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
            window.on_mouse_event(move |event: &MouseUpEvent, phase, window, cx| {
                if phase.capture()
                    && event.button == MouseButton::Left
                    && released.read(cx).resize.is_some()
                {
                    released.update(cx, |state, cx| {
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
