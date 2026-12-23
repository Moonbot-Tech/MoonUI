//! Guards what a tab strip paints under each theme skin and which mouse gestures select or close
//! its tabs.

use std::{cell::RefCell, rc::Rc};

use gpui::{
    Context, InteractiveElement as _, IntoElement, Modifiers, MouseButton, ParentElement as _,
    Pixels, Point, Render, Styled as _, TestAppContext, VisualTestContext, Window, div, point, px,
};

use super::{MoonTabItem, MoonTabStrip, strip_facet_rule};
use crate::moon::{MoonPalette, MoonSkin, MoonTheme, MoonThemeTokens, rgba_from};

/// Theme tokens for `palette` drawn with `skin`, at the default scale.
fn skin_tokens(palette: MoonPalette, skin: MoonSkin) -> MoonThemeTokens {
    MoonThemeTokens {
        palette,
        skin,
        ..MoonThemeTokens::default()
    }
}

/// Catches `tab.rs:strip_facet_rule` ignoring the skin: every flat theme would lose the strip's
/// `shell_high` fill and its solid bottom line, which `render_with_theme` keeps only while this
/// answers `None`.
#[test]
fn a_flat_strip_keeps_its_fill_and_solid_line() {
    for palette in [
        MoonPalette::TERMINAL,
        MoonPalette::LIGHT,
        MoonPalette::GRAPHITE,
        MoonPalette::OBSIDIAN,
    ] {
        assert_eq!(
            strip_facet_rule(palette, &skin_tokens(palette, MoonSkin::Flat)),
            None
        );
    }
}

/// Catches `tab.rs:strip_facet_rule` taking the palette from the tokens instead of the palette
/// the strip was asked to paint with, or drawing the rule at the flat line's strength: a
/// faceted strip would carry a hard line across a surface that is meant to fade at its ends.
#[test]
fn a_faceted_strip_draws_a_faint_rule_in_the_overlay_ink_of_its_own_palette() {
    let tokens = skin_tokens(MoonPalette::TERMINAL, MoonSkin::Facet);
    let p = MoonPalette::OBSIDIAN;

    assert_eq!(
        strip_facet_rule(p, &tokens),
        Some(rgba_from(p.overlay, 0.07))
    );
}

/// What the strip, or the element around it, reported for a mouse gesture.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum TabEvent {
    /// `on_click` ran for the tab at this index.
    Select(usize),
    /// `on_close` ran for the tab at this index.
    Close(usize),
    /// A middle-button release travelled past the strip to its parent.
    MiddleReachedParent,
}

/// Events in the order they were reported, shared between a harness and its test.
type TabEventLog = Rc<RefCell<Vec<TabEvent>>>;

/// A window rendering two closable tabs, one tab that is not closable and one disabled closable
/// tab, in that order.
struct TabStripHarness {
    events: TabEventLog,
    handles_close: bool,
}

impl Render for TabStripHarness {
    /// Render the strip with handlers that log each call, inside a parent that logs every
    /// middle-button release the strip let through.
    fn render(&mut self, _window: &mut Window, _cx: &mut Context<Self>) -> impl IntoElement {
        let selects = self.events.clone();
        let closes = self.events.clone();
        let passed = self.events.clone();
        let mut strip = MoonTabStrip::new("tabs-under-test")
            .items([
                MoonTabItem::new("ALPHA").badge("3").closable(true),
                MoonTabItem::new("BRAVO").closable(true),
                MoonTabItem::new("CHARLIE"),
                MoonTabItem::new("DELTA").closable(true).disabled(true),
            ])
            .on_click(move |ix, _, _, _| selects.borrow_mut().push(TabEvent::Select(ix)));
        if self.handles_close {
            strip = strip.on_close(move |ix, _, _, _| {
                closes.borrow_mut().push(TabEvent::Close(ix));
            });
        }
        div()
            .size_full()
            .on_mouse_up(MouseButton::Middle, move |_, _, _| {
                passed.borrow_mut().push(TabEvent::MiddleReachedParent);
            })
            .child(strip)
    }
}

/// Open the harness window painted with `palette`; `handles_close` says whether the strip gets
/// an `on_close` handler.
fn open_tabs(
    cx: &mut TestAppContext,
    palette: MoonPalette,
    handles_close: bool,
) -> (VisualTestContext, TabEventLog) {
    cx.update(crate::init);
    cx.update(|cx| MoonTheme::global_mut(cx).palette = palette);
    let events = TabEventLog::default();
    let window = cx.add_window({
        let events = events.clone();
        move |_, _| TabStripHarness {
            events,
            handles_close,
        }
    });
    let mut cx = VisualTestContext::from_window(window.into(), cx);
    cx.update(|window, _| window.refresh());
    cx.run_until_parked();
    (cx, events)
}

/// A point on the label of the tab whose debug selector is `tab`: just inside its left padding.
fn label_of(cx: &mut VisualTestContext, tab: &'static str) -> Point<Pixels> {
    let bounds = cx.debug_bounds(tab).expect("the tab is rendered");
    point(bounds.left() + px(12.0), bounds.center().y)
}

/// The middle of the close control whose debug selector is `close`.
fn close_control_of(cx: &mut VisualTestContext, close: &'static str) -> Point<Pixels> {
    cx.debug_bounds(close)
        .expect("the close control is rendered")
        .center()
}

/// Press `button` at `from`, release it at `to`, and return what was reported meanwhile.
fn press_and_release(
    cx: &mut VisualTestContext,
    events: &TabEventLog,
    button: MouseButton,
    from: Point<Pixels>,
    to: Point<Pixels>,
) -> Vec<TabEvent> {
    events.borrow_mut().clear();
    cx.simulate_mouse_down(from, button, Modifiers::default());
    cx.simulate_mouse_up(to, button, Modifiers::default());
    cx.run_until_parked();
    events.borrow().clone()
}

/// Catches `tab.rs:render_moon_tab` losing its middle-button listener, which leaves the small
/// close control as the only way to close a tab, or binding a second one on the close control,
/// which would close two tabs with one click there.
#[gpui::test]
fn a_middle_click_anywhere_on_a_closable_tab_closes_it_once(cx: &mut TestAppContext) {
    for palette in [MoonPalette::TERMINAL, MoonPalette::LIGHT] {
        let (mut cx, events) = open_tabs(cx, palette, true);
        let label = label_of(&mut cx, "moon-tab:0");
        let close = close_control_of(&mut cx, "moon-tab-close:0");
        let badge = close - point(px(24.0), px(0.0));
        let disabled = label_of(&mut cx, "moon-tab:3");

        for (at, ix) in [(label, 0), (badge, 0), (close, 0), (disabled, 3)] {
            assert_eq!(
                press_and_release(&mut cx, &events, MouseButton::Middle, at, at),
                [TabEvent::Close(ix)],
                "middle click at {at:?}"
            );
        }
    }
}

/// Catches closing on the press or on the release alone: a user who presses on one tab and
/// moves off it to change their mind would still lose a tab.
#[gpui::test]
fn a_middle_press_released_on_another_tab_closes_nothing(cx: &mut TestAppContext) {
    let (mut cx, events) = open_tabs(cx, MoonPalette::TERMINAL, true);
    let first = label_of(&mut cx, "moon-tab:0");
    let second = label_of(&mut cx, "moon-tab:1");

    assert_eq!(
        press_and_release(&mut cx, &events, MouseButton::Middle, first, second),
        [TabEvent::MiddleReachedParent]
    );
}

/// Catches dropping the button check in `tab.rs:render_moon_tab`: aux clicks report the right
/// button as well, so a right click would close the tab under the pointer.
#[gpui::test]
fn a_right_click_closes_nothing(cx: &mut TestAppContext) {
    let (mut cx, events) = open_tabs(cx, MoonPalette::TERMINAL, true);
    let label = label_of(&mut cx, "moon-tab:0");
    let close = close_control_of(&mut cx, "moon-tab-close:0");

    for at in [label, close] {
        assert_eq!(
            press_and_release(&mut cx, &events, MouseButton::Right, at, at),
            []
        );
    }
}

/// Catches binding the middle button regardless of `closable` or of `on_close`: a pinned tab
/// would close, or the strip would swallow a click it does nothing with.
#[gpui::test]
fn a_tab_that_cannot_close_lets_the_middle_click_through(cx: &mut TestAppContext) {
    for (handles_close, tab) in [(true, "moon-tab:2"), (false, "moon-tab:0")] {
        let (mut cx, events) = open_tabs(cx, MoonPalette::TERMINAL, handles_close);
        let label = label_of(&mut cx, tab);

        assert_eq!(
            press_and_release(&mut cx, &events, MouseButton::Middle, label, label),
            [TabEvent::MiddleReachedParent],
            "{tab}, on_close set: {handles_close}"
        );
    }
}

/// Catches the middle-button listener taking over the left button: a left click on the label
/// must still select the tab, and one on the close control must close it without selecting it.
#[gpui::test]
fn a_left_click_still_selects_and_the_close_control_still_closes(cx: &mut TestAppContext) {
    let (mut cx, events) = open_tabs(cx, MoonPalette::TERMINAL, true);
    let label = label_of(&mut cx, "moon-tab:1");
    let close = close_control_of(&mut cx, "moon-tab-close:1");

    assert_eq!(
        press_and_release(&mut cx, &events, MouseButton::Left, label, label),
        [TabEvent::Select(1)]
    );
    assert_eq!(
        press_and_release(&mut cx, &events, MouseButton::Left, close, close),
        [TabEvent::Close(1)]
    );
}
