//! Tab and Shift-Tab traversal through `Root` around a focus trap.

use super::FocusTrapElement as _;
use crate::Root;
use gpui::{
    AppContext as _, Context, FocusHandle, InteractiveElement as _, IntoElement,
    ParentElement as _, Render, Styled as _, TestAppContext, VisualTestContext, Window, div, px,
};

/// Tab stops in paint order: `before`, then the trap holding `inside`, then `after`.
struct TrapView {
    before: FocusHandle,
    trap: FocusHandle,
    inside: Vec<FocusHandle>,
    after: FocusHandle,
}

impl Render for TrapView {
    /// Lays out one focusable box per handle, the `inside` ones within the focus trap.
    fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
        let stop = |handle: &FocusHandle| {
            div()
                .track_focus(&handle.clone().tab_stop(true))
                .size(px(20.))
        };
        div()
            .size_full()
            .child(stop(&self.before))
            .child(
                div()
                    .children(self.inside.iter().map(stop))
                    .focus_trap("trap", &self.trap),
            )
            .child(stop(&self.after))
    }
}

/// Opens a `Root` window over a [`TrapView`] whose trap holds `inside_count` tab stops.
///
/// Returns the window context and the handles `[before, trap, after, inside...]`.
fn open_trap(
    cx: &mut TestAppContext,
    inside_count: usize,
) -> (VisualTestContext, Vec<FocusHandle>) {
    cx.update(crate::init);
    let handles: Vec<FocusHandle> =
        cx.update(|cx| (0..3 + inside_count).map(|_| cx.focus_handle()).collect());
    let window = cx.add_window({
        let handles = handles.clone();
        move |window, cx| {
            let view = cx.new(|_| TrapView {
                before: handles[0].clone(),
                trap: handles[1].clone(),
                after: handles[2].clone(),
                inside: handles[3..].to_vec(),
            });
            Root::new(view, window, cx).bordered(false)
        }
    });
    let cx = VisualTestContext::from_window(window.into(), cx);
    cx.run_until_parked();
    (cx, handles)
}

/// Focuses `from`, presses `keystroke` and asserts that `to` holds the focus afterwards.
#[track_caller]
fn assert_moves(
    cx: &mut VisualTestContext,
    keystroke: &str,
    from: &FocusHandle,
    to: &FocusHandle,
    why: &str,
) {
    cx.update(|window, cx| window.focus(from, cx));
    cx.run_until_parked();
    cx.simulate_keystrokes(keystroke);
    assert!(cx.update(|window, _| to.is_focused(window)), "{why}");
}

/// Catches `root.rs` letting Tab or Shift-Tab leave a focus trap, or stepping the wrong way in
/// it: keyboard focus would move behind an open dialog.
#[gpui::test]
fn tab_cycles_inside_a_focus_trap_in_both_directions(cx: &mut TestAppContext) {
    let (mut cx, handles) = open_trap(cx, 3);
    let cx = &mut cx;
    let [first, second, third] = &handles[3..] else {
        panic!("three stops were opened inside the trap");
    };

    assert_moves(cx, "tab", first, second, "Tab steps forward in the trap");
    assert_moves(cx, "tab", third, first, "Tab wraps to the first stop");
    assert_moves(
        cx,
        "shift-tab",
        third,
        second,
        "Shift-Tab steps back in the trap",
    );
    assert_moves(
        cx,
        "shift-tab",
        first,
        third,
        "Shift-Tab wraps to the last stop",
    );
}

/// Catches `root.rs` applying the trap to focus outside it: Tab would stop walking the window's
/// ordinary controls while a trap is on screen.
#[gpui::test]
fn tab_outside_a_focus_trap_walks_the_whole_window(cx: &mut TestAppContext) {
    let (mut cx, handles) = open_trap(cx, 2);
    let cx = &mut cx;
    let [before, _, after, first, last] = &handles[..] else {
        panic!("two stops were opened inside the trap");
    };

    assert_moves(cx, "tab", before, first, "Tab enters the trap");
    assert_moves(cx, "tab", after, before, "Tab wraps past the window end");
    assert_moves(cx, "shift-tab", after, last, "Shift-Tab enters the trap");
    assert_moves(
        cx,
        "shift-tab",
        before,
        after,
        "Shift-Tab wraps past the window start",
    );
}

/// Catches `root.rs` losing the bound on its search for a stop inside the trap: Tab in a dialog
/// without a focusable control would hang the window.
///
/// One step leaves the trap and at most 100 more look for a way back, so focus makes 101 steps
/// over the two outside stops. The count is odd: it ends on the stop the first step reached.
#[gpui::test]
fn tab_in_a_trap_without_stops_gives_up(cx: &mut TestAppContext) {
    let (mut cx, handles) = open_trap(cx, 0);
    let cx = &mut cx;
    let [before, trap, after] = &handles[..] else {
        panic!("no stop was opened inside the trap");
    };

    assert_moves(cx, "tab", trap, after, "Tab gives up after 101 steps");
    assert_moves(
        cx,
        "shift-tab",
        trap,
        before,
        "Shift-Tab gives up after 101 steps",
    );
}
