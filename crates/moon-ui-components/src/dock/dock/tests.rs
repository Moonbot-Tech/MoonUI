//! Unit tests for the panel subscriptions a [`Dock`] sets up on its dock area.

use std::{cell::Cell, rc::Rc};

use gpui::{AppContext as _, Axis, Entity, EventEmitter, TestAppContext, VisualTestContext, px};

use super::{Dock, DockPlacement};
use crate::dock::{DockArea, DockEvent, DockItem, PanelEvent, StackPanel, TabPanel, Tiles};

/// Emits one layout change from `view` and returns how many the dock area reported for it.
fn reported_layout_changes<V: EventEmitter<PanelEvent>>(
    view: &Entity<V>,
    reported: &Rc<Cell<usize>>,
    cx: &mut VisualTestContext,
) -> usize {
    reported.set(0);
    view.update(cx, |_, cx| cx.emit(PanelEvent::LayoutChanged));
    cx.run_until_parked();
    reported.get()
}

/// Catches `Dock::subscribe_panel_events` skipping a kind of container, or the items nested in a
/// split, or subscribing one twice: a layout change inside a restored dock would then never reach
/// the application that saves the layout, or reach it more than once.
///
/// The items are assembled by hand because the `DockItem` constructors subscribe on their own.
#[gpui::test]
fn restored_dock_reports_each_container_once(cx: &mut TestAppContext) {
    cx.update(crate::init);
    let (area, cx) = cx.add_window_view(|window, cx| DockArea::new("area", None, window, cx));
    let weak_area = area.downgrade();

    let (tabs, split, tiles) = cx.update(|window, cx| {
        (
            cx.new(|cx| TabPanel::new(None, weak_area.clone(), window, cx)),
            cx.new(|cx| StackPanel::new(Axis::Horizontal, window, cx)),
            cx.new(|cx| Tiles::new(window, cx)),
        )
    });
    let item = DockItem::Split {
        axis: Axis::Horizontal,
        size: None,
        items: vec![
            DockItem::Tabs {
                size: None,
                items: vec![],
                active_ix: 0,
                view: tabs.clone(),
            },
            DockItem::Tiles {
                size: None,
                items: vec![],
                view: tiles.clone(),
            },
        ],
        sizes: vec![None, None],
        view: split.clone(),
    };

    let reported = Rc::new(Cell::new(0));
    let _subscription = cx.update(|_, cx| {
        let reported = reported.clone();
        cx.subscribe(&area, move |_, event: &DockEvent, _| {
            if matches!(event, DockEvent::LayoutChanged) {
                reported.set(reported.get() + 1);
            }
        })
    });
    assert_eq!(reported_layout_changes(&tabs, &reported, cx), 0);
    assert_eq!(reported_layout_changes(&split, &reported, cx), 0);
    assert_eq!(reported_layout_changes(&tiles, &reported, cx), 0);

    // The dock area may be the entity being updated while a dock is built, so the subscriptions
    // have to wait for the end of the update instead of borrowing it again.
    let _dock = area.update_in(cx, |area, window, cx| {
        let before = area._subscriptions.len();
        let dock = cx.new(|cx| {
            Dock::from_state(
                weak_area.clone(),
                DockPlacement::Left,
                px(200.),
                item,
                true,
                window,
                cx,
            )
        });
        assert_eq!(area._subscriptions.len(), before);
        dock
    });
    cx.run_until_parked();

    assert_eq!(reported_layout_changes(&tabs, &reported, cx), 1);
    assert_eq!(reported_layout_changes(&split, &reported, cx), 1);
    assert_eq!(reported_layout_changes(&tiles, &reported, cx), 1);
}
