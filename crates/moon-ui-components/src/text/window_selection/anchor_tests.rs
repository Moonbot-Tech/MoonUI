//! Tests for which view a selection drag marks as selecting and auto-scrolls.

use crate::{
    Root,
    text::{TextView, TextViewState},
};
use gpui::{
    AppContext as _, Context, Entity, IntoElement, Modifiers, MouseButton, ParentElement as _,
    Pixels, Render, Styled as _, TestAppContext, VisualTestContext, Window, div, point, px,
};

/// Height of the blank strip above the text view.
const BLANK: Pixels = px(100.);
/// A window y inside the blank strip, over no text view.
const IN_BLANK: Pixels = px(20.);
/// A window y in the middle of the view, away from both auto-scroll edges.
const MID_VIEW: Pixels = px(200.);
/// A window y 2px above the view's bottom edge, inside the auto-scroll zone.
const NEAR_BOTTOM: Pixels = px(298.);

/// One scrollable, selectable text view spanning y 100..300 below a blank strip.
struct ScrollableTextTestView {
    text: Entity<TextViewState>,
}

impl Render for ScrollableTextTestView {
    fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
        div().size_full().pt(BLANK).child(
            div()
                .h(px(200.))
                .child(TextView::new(&self.text).selectable(true).scrollable(true)),
        )
    }
}

/// Open a window on the test view and return its text state.
fn setup(cx: &mut TestAppContext) -> (Entity<TextViewState>, &mut VisualTestContext) {
    cx.update(crate::init);
    let text = cx.new(|cx| TextViewState::markdown(&"A paragraph.\n\n".repeat(50), cx));
    let (_, cx) = cx.add_window_view({
        let text = text.clone();
        move |window, cx| {
            let view = cx.new(|_| ScrollableTextTestView { text });
            Root::new(view, window, cx)
        }
    });
    cx.run_until_parked();
    draw(cx);
    (text, cx)
}

/// Draw one frame, refreshing view bounds and hitboxes.
fn draw(cx: &mut VisualTestContext) {
    cx.update(|window, cx| {
        let _ = window.draw(cx);
    });
}

/// Press the left button at window height `y`.
fn press(y: Pixels, cx: &mut VisualTestContext) {
    cx.simulate_mouse_down(point(px(5.), y), MouseButton::Left, Modifiers::default());
    draw(cx);
}

/// Drag the held left button to window height `y`.
fn drag_to(y: Pixels, cx: &mut VisualTestContext) {
    cx.simulate_mouse_move(
        point(px(60.), y),
        Some(MouseButton::Left),
        Modifiers::default(),
    );
}

/// Release the left button at window height `y`.
fn release(y: Pixels, cx: &mut VisualTestContext) {
    cx.simulate_mouse_up(point(px(60.), y), MouseButton::Left, Modifiers::default());
}

/// Return whether the view is marked as selecting, and whether it is auto-scrolling.
fn selecting_and_scrolling(
    text: &Entity<TextViewState>,
    cx: &mut VisualTestContext,
) -> (bool, bool) {
    text.read_with(cx, |state, _| {
        (state.is_selecting, state.auto_scroll.is_active())
    })
}

/// Catches `end_text_selection` no longer reaching the pressed view, which would leave it
/// scrolling on its own after the button is released, and `update_text_selection` no longer
/// reaching it, which would stop a drag from extending past the visible text.
#[gpui::test]
fn a_drag_pressed_in_a_view_scrolls_it_until_release(cx: &mut TestAppContext) {
    let (text, cx) = setup(cx);

    press(MID_VIEW, cx);
    assert_eq!(selecting_and_scrolling(&text, cx), (true, false));

    drag_to(NEAR_BOTTOM, cx);
    assert_eq!(selecting_and_scrolling(&text, cx), (true, true));

    release(NEAR_BOTTOM, cx);
    assert_eq!(selecting_and_scrolling(&text, cx), (false, false));
}

/// Catches dropping the `inside` check on the anchor: a drag that began in blank space would
/// then scroll the nearest view, and its release would reset a view it never marked.
#[gpui::test]
fn a_drag_pressed_in_blank_space_leaves_the_nearest_view_alone(cx: &mut TestAppContext) {
    let (text, cx) = setup(cx);

    press(IN_BLANK, cx);
    drag_to(NEAR_BOTTOM, cx);
    assert_eq!(selecting_and_scrolling(&text, cx), (false, false));

    // The release has no visible effect on an unmarked view, so mark it by hand.
    text.update(cx, |state, _| state.is_selecting = true);
    release(NEAR_BOTTOM, cx);
    assert_eq!(selecting_and_scrolling(&text, cx), (true, false));
}
