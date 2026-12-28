//! Exercise resolved themes through real window updates, element phases, input and overlays.

use super::{BaseTheme, MoonTheme, MoonThemeConfig, MoonThemeScope};
use crate::{
    ActiveTheme as _, Root, WindowExt as _,
    moon::{
        MoonContextMenuWindowExt as _, MoonInput, MoonMenuItem, MoonPalette, MoonPopover, MoonSize,
        ThemeMode, foundation, rgba_from,
    },
    notification::Notification,
    scroll::ScrollbarShow,
    tooltip::ManagedTooltipExt as _,
};
use gpui::{
    AnyView, AnyWindowHandle, App, AppContext as _, Context, Empty, Entity, FocusHandle, Hsla,
    InteractiveElement as _, IntoElement, Keystroke, Modifiers, MouseButton, ParentElement as _,
    Pixels, Point, Render, StatefulInteractiveElement as _, StyleRefinement, Styled as _,
    TestAppContext, VisualTestContext, Window, canvas, div, point, px,
};
use std::{
    any::type_name,
    cell::{Cell, RefCell},
    panic::{AssertUnwindSafe, catch_unwind},
    rc::Rc,
    time::Duration,
};

/// Use a third app palette so an accidental fallback is visible in both modes.
fn app() -> TestAppContext {
    let app = TestAppContext::single();
    app.update(|cx| {
        foundation::init(cx);
        MoonTheme::install_config(MoonThemeConfig::moon_graphite(), cx);
    });
    app
}

/// Distinguish every dimension of the two test themes, including typography before scaling.
fn config(light: bool) -> MoonThemeConfig {
    if light {
        let mut config = MoonThemeConfig::moon_light()
            .with_tier(MoonSize::Xl)
            .with_font_delta(3.)
            .with_zoom(1.5);
        config.light.typography.font_size = 15.;
        config
    } else {
        let mut config = MoonThemeConfig::moon_terminal()
            .with_tier(MoonSize::Xs)
            .with_font_delta(1.)
            .with_zoom(1.25);
        config.dark.typography.font_size = 13.;
        config
    }
}

/// A snapshot of independent public readers and applied geometry.
#[derive(Clone, Copy, Debug, PartialEq)]
struct Sample {
    shell: u32,
    token_shell: u32,
    tier: MoonSize,
    delta: f32,
    background: Hsla,
    rem: Pixels,
    zoom: f32,
    applied: f32,
}

impl Sample {
    /// Read the destination at the time of the callback.
    fn read(window: &Window, cx: &App) -> Self {
        let tokens = MoonTheme::active_tokens(cx);
        Self {
            shell: MoonPalette::active(cx).shell,
            token_shell: tokens.palette.shell,
            tier: tokens.scale.tier,
            delta: tokens.scale.font_delta,
            background: cx.theme().background,
            rem: window.rem_size(),
            zoom: MoonTheme::content_zoom(cx),
            applied: window.content_zoom(),
        }
    }

    /// Derive expected values from the fixture inputs, independently of the theme projection.
    fn expected(light: bool) -> Self {
        let (palette, tier, delta, rem, zoom) = if light {
            (MoonPalette::LIGHT, MoonSize::Xl, 3., 18., 1.5)
        } else {
            (MoonPalette::TERMINAL, MoonSize::Xs, 1., 14., 1.25)
        };
        Self {
            shell: palette.shell,
            token_shell: palette.shell,
            tier,
            delta,
            background: rgba_from(palette.window, 1.),
            rem: px(rem),
            zoom,
            applied: zoom,
        }
    }

    /// A subtree can change all measurements except the enclosing viewport zoom.
    fn scoped(light: bool) -> Self {
        let zoom = Self::expected(!light).zoom;
        Self {
            zoom,
            applied: zoom,
            ..Self::expected(light)
        }
    }
}

/// Store samples by element and phase so missing overlays cannot pass vacuously.
#[derive(Clone, Default)]
struct Log(Rc<RefCell<Vec<(&'static str, &'static str, Sample)>>>);

impl Log {
    /// Snapshot one callback under its actual reader context.
    fn record(&self, label: &'static str, phase: &'static str, window: &Window, cx: &App) {
        self.0
            .borrow_mut()
            .push((label, phase, Sample::read(window, cx)));
    }

    /// Verify every phase, including the first frame and any subsequent redraws.
    fn check(&self, label: &str, expected: Sample) {
        for phase in ["render", "prepaint", "paint"] {
            let entries = self.0.borrow();
            let mut matching = entries
                .iter()
                .filter(|(name, step, _)| *name == label && *step == phase)
                .peekable();
            assert!(matching.peek().is_some(), "missing {label} {phase}");
            for (_, _, actual) in matching {
                assert_eq!(*actual, expected, "{label} {phase}");
            }
        }
    }

    /// Read the last event without assuming a specific number of intermediate draws.
    fn last(&self, label: &str) -> Sample {
        self.0
            .borrow()
            .iter()
            .rev()
            .find(|(name, _, _)| *name == label)
            .unwrap_or_else(|| panic!("missing {label}"))
            .2
    }
}

/// A view that samples layout-time render and both drawing passes.
struct Probe(&'static str, Log);

impl Render for Probe {
    /// Give the view a selector so the test drives actual popup geometry.
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let label = self.0;
        self.1.record(label, "render", window, cx);
        let before = self.1.clone();
        let after = self.1.clone();
        div()
            .debug_selector(move || label.to_owned())
            .size(px(24.))
            .child(
                canvas(
                    move |_, window, cx| before.record(label, "prepaint", window, cx),
                    move |_, _, window, cx| after.record(label, "paint", window, cx),
                )
                .size_full(),
            )
    }
}

/// Optional scope configuration changed externally between frames.
type Choice = Rc<RefCell<Option<MoonThemeConfig>>>;

/// A window with distinct triggers for each overlay and an unscoped sibling.
struct Surface {
    log: Log,
    scope: Choice,
}

/// Install a root-owned menu with a real interactive row.
fn open_menu(window: &mut Window, cx: &mut App, log: Log) {
    log.record("trigger", "event", window, cx);
    window.open_moon_context_menu(
        cx,
        "probe-menu",
        point(px(320.), px(180.)),
        vec![MoonMenuItem::new("Select").on_click(move |_, window, cx| {
            log.record("row", "event", window, cx);
            window.close_context_menu(cx);
        })],
        180.,
    );
}

impl Render for Surface {
    /// Keep popup anchors away from the mouse targets and from each other.
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let tip = self.log.clone();
        let managed = self.log.clone();
        let menu = self.log.clone();
        let right = self.log.clone();
        let outside = self.log.clone();
        let body = div()
            .flex()
            .gap(px(12.))
            .child(cx.new(|_| Probe("inside", self.log.clone())))
            .child(
                div()
                    .id("regular")
                    .debug_selector(|| "regular".into())
                    .size(px(40.))
                    .tooltip(move |_, cx| cx.new(|_| Probe("gpui-tip", tip.clone())).into()),
            )
            .child(
                div()
                    .id("managed")
                    .debug_selector(|| "managed".into())
                    .relative()
                    .size(px(40.))
                    .managed_tooltip(move |window, cx| {
                        managed.record("managed-builder", "build", window, cx);
                        cx.new(|_| Probe("managed-tip", managed.clone())).into()
                    }),
            )
            .child(
                div()
                    .id("menu")
                    .debug_selector(|| "menu".into())
                    .size(px(40.))
                    .on_click(move |_, window, cx| open_menu(window, cx, menu.clone()))
                    .on_mouse_down(MouseButton::Right, move |_, window, cx| {
                        open_menu(window, cx, right.clone())
                    }),
            )
            .child(
                MoonPopover::new("probe-popover")
                    .open(true)
                    .trigger(div().size(px(40.)))
                    .content(cx.new(|_| Probe("popup", self.log.clone()))),
            );
        let body = if let Some(config) = self.scope.borrow().clone() {
            MoonThemeScope::new(config).child(body).into_any_element()
        } else {
            body.into_any_element()
        };
        div()
            .size_full()
            .child(body)
            .child(cx.new(|_| Probe("outside", self.log.clone())))
            .child(
                div()
                    .id("other")
                    .debug_selector(|| "other".into())
                    .size(px(40.))
                    .on_mouse_down(MouseButton::Right, move |_, window, cx| {
                        open_menu(window, cx, outside.clone())
                    }),
            )
    }
}

/// Open a root before installing the override, exercising the very first frame.
fn surface(app: &mut TestAppContext, light: bool, scope: Choice) -> (VisualTestContext, Log) {
    let log = Log::default();
    let handle = app.add_window(|window, cx| {
        let view = cx.new(|_| Surface {
            log: log.clone(),
            scope,
        });
        let root = Root::new(view, window, cx).bordered(false);
        MoonTheme::set_window_config(window, Some(config(light)), cx);
        root
    });
    (VisualTestContext::from_window(handle.into(), app), log)
}

/// Pump real frames until a selector has rendered and convert its centre to platform units.
fn target(cx: &mut VisualTestContext, selector: &'static str) -> Point<Pixels> {
    for _ in 0..8 {
        cx.update(|window, _| window.refresh());
        cx.run_until_parked();
        if let Some(bounds) = cx.debug_bounds(selector) {
            let zoom = cx.update(|window, _| window.content_zoom());
            return bounds.center().map(|p| p * zoom);
        }
    }
    panic!("missing rendered selector {selector}")
}

/// Start a real hover episode before advancing the deterministic dispatcher.
fn hover(cx: &mut VisualTestContext, selector: &'static str) {
    let position = target(cx, selector);
    cx.simulate_mouse_move(position, None, Modifiers::default());
    cx.run_until_parked();
}

/// Advance past the hover delay and require the tooltip to appear.
fn show_tip(cx: &mut VisualTestContext, selector: &'static str) {
    cx.dispatcher.advance_clock(Duration::from_millis(850));
    cx.run_until_parked();
    target(cx, selector);
}

/// A rendered row receives the menu's theme, even though its root is outside the trigger.
fn choose_row(cx: &mut VisualTestContext) {
    let position = target(cx, "probe-menu:menu:popup:item:0");
    cx.simulate_mouse_move(position, None, Modifiers::default());
    cx.simulate_click(position, Modifiers::default());
}

/// Bypassing the override in any reader leaks the app theme into one of two alternating windows.
#[test]
fn windows_with_their_own_configs_keep_palette_rem_and_zoom() {
    let mut app = app();
    let (mut a, dark) = surface(&mut app, false, Choice::default());
    let (mut b, light) = surface(&mut app, true, Choice::default());
    for (cx, log, mode) in [(&mut a, &dark, false), (&mut b, &light, true)] {
        log.check("inside", Sample::expected(mode));
        target(cx, "popup");
        hover(cx, "regular");
        show_tip(cx, "gpui-tip");
    }
    for (cx, log, mode) in [(&mut a, &dark, false), (&mut b, &light, true)] {
        target(cx, "popup");
        for name in ["inside", "popup", "gpui-tip"] {
            log.check(name, Sample::expected(mode));
        }
    }
}

/// Scoped overlays and clicks inherit local colours and rem size without changing sibling input.
#[test]
fn a_scope_themes_its_child_and_its_popups() {
    for light in [false, true] {
        let mut app = app();
        let (mut cx, log) = surface(&mut app, !light, Rc::new(RefCell::new(Some(config(light)))));
        let expected = Sample::scoped(light);
        hover(&mut cx, "regular");
        show_tip(&mut cx, "gpui-tip");
        hover(&mut cx, "managed");
        show_tip(&mut cx, "managed-tip");
        for name in ["inside", "popup", "gpui-tip", "managed-tip"] {
            log.check(name, expected);
        }
        log.check("outside", Sample::expected(!light));
        assert_eq!(log.last("managed-builder"), expected);
        let position = target(&mut cx, "menu");
        cx.simulate_mouse_move(position, None, Modifiers::default());
        cx.simulate_click(position, Modifiers::default());
        assert_eq!(
            log.last("trigger").background,
            expected.background,
            "scoped click read window colours"
        );
        assert_eq!(
            log.last("trigger").rem,
            expected.rem,
            "scoped click lost rem"
        );
        choose_row(&mut cx);
        assert_eq!(
            log.last("row").shell,
            expected.shell,
            "scoped menu lost theme"
        );
        let outside = target(&mut cx, "other");
        cx.simulate_mouse_move(outside, None, Modifiers::default());
        cx.simulate_mouse_down(outside, MouseButton::Right, Modifiers::default());
        assert_eq!(
            log.last("trigger").rem,
            Sample::expected(!light).rem,
            "sibling inherited scoped rem"
        );
    }
}

/// A hover-time copy or a new cell per render would display the previous configuration.
#[test]
fn managed_tooltip_follows_a_scope_change_during_hover_delay() {
    for light in [false, true] {
        let mut app = app();
        let scope = Rc::new(RefCell::new(Some(config(!light))));
        let (mut cx, log) = surface(&mut app, !light, scope.clone());
        hover(&mut cx, "managed");
        assert!(cx.debug_bounds("managed-tip").is_none());
        *scope.borrow_mut() = Some(config(light));
        cx.update(|window, _| window.refresh());
        show_tip(&mut cx, "managed-tip");
        log.check("managed-tip", Sample::scoped(light));
    }
}

/// A visible tooltip needs one follow-up draw after its trigger publishes a new scope.
#[test]
fn visible_managed_tooltip_repaints_once_when_its_scope_changes() {
    for light in [false, true] {
        let mut app = app();
        let scope = Rc::new(RefCell::new(Some(config(!light))));
        let (mut cx, log) = surface(&mut app, !light, scope.clone());
        hover(&mut cx, "managed");
        show_tip(&mut cx, "managed-tip");
        cx.dispatcher.advance_clock(Duration::from_secs(1));
        cx.simulate_frame();
        log.check("managed-tip", Sample::expected(!light));
        log.0.borrow_mut().clear();

        *scope.borrow_mut() = Some(config(light));
        let handle = cx.update(|window, _| {
            window.refresh();
            window.window_handle()
        });
        cx.run_until_parked();
        let paints: Vec<_> = log
            .0
            .borrow()
            .iter()
            .filter(|(name, phase, _)| *name == "managed-tip" && *phase == "paint")
            .map(|(_, _, sample)| *sample)
            .collect();
        assert_eq!(
            paints.last(),
            Some(&Sample::scoped(light)),
            "visible tooltip kept its previous theme"
        );
        assert_eq!(paints.len(), 2, "expected one follow-up draw");

        let requests = app.frame_request_count(handle);
        for _ in 0..3 {
            cx.update(|_, _| {});
            cx.run_until_parked();
        }
        assert_eq!(
            app.frame_request_count(handle),
            requests,
            "idle tooltip requested another frame"
        );
    }
}

/// Omitting the root menu wrapper loses the right-click scope or leaks it to the next menu.
#[test]
fn context_menus_follow_the_right_clicked_subtree() {
    for light in [false, true] {
        let mut app = app();
        let (mut cx, log) = surface(&mut app, !light, Rc::new(RefCell::new(Some(config(light)))));
        for (selector, mode) in [("menu", light), ("other", !light)] {
            let position = target(&mut cx, selector);
            cx.simulate_mouse_move(position, None, Modifiers::default());
            cx.simulate_mouse_down(position, MouseButton::Right, Modifiers::default());
            cx.simulate_mouse_up(position, MouseButton::Right, Modifiers::default());
            choose_row(&mut cx);
            assert_eq!(
                log.last("row").background,
                Sample::expected(mode).background,
                "context menu used wrong base"
            );
        }
    }
}

/// Refreshing every window on opening a menu would repaint the unrelated window.
#[test]
fn a_click_opens_the_menu_in_the_window_theme_and_leaves_the_other_window_alone() {
    let mut app = app();
    let (mut cx, log) = surface(&mut app, true, Choice::default());
    let b = plain(&mut app, Some(config(false)));
    let before = app.frame_request_count(b);
    let position = target(&mut cx, "menu");
    cx.simulate_mouse_move(position, None, Modifiers::default());
    cx.simulate_click(position, Modifiers::default());
    choose_row(&mut cx);
    assert_eq!(
        log.last("row").background,
        Sample::expected(true).background
    );
    assert_eq!(
        app.frame_request_count(b),
        before,
        "menu repainted another window"
    );
}

/// Open a bare root so a Moon root cannot repair a missing setter operation.
fn plain(app: &mut TestAppContext, config: Option<MoonThemeConfig>) -> AnyWindowHandle {
    app.add_window(|window, cx| {
        MoonTheme::set_window_config(window, config, cx);
        Empty
    })
    .into()
}

/// Read from a window update without forcing a draw.
fn sample(app: &mut TestAppContext, handle: AnyWindowHandle) -> Sample {
    app.update_window(handle, |_, window, cx| Sample::read(window, cx))
        .unwrap()
}

/// Installing an app palette must leave the override attached while other windows follow it.
#[test]
fn installing_an_app_theme_leaves_an_override_in_place() {
    let mut app = app();
    app.update(|cx| MoonTheme::install_config(config(true), cx));
    let a = plain(&mut app, Some(config(false)));
    let b = plain(&mut app, None);
    assert_eq!(sample(&mut app, b).shell, MoonPalette::LIGHT.shell);
    app.update(|cx| MoonTheme::install_config(MoonThemeConfig::moon_graphite(), cx));
    assert_eq!(
        sample(&mut app, a),
        Sample::expected(false),
        "installation replaced window theme"
    );
    assert_eq!(sample(&mut app, b).shell, MoonPalette::GRAPHITE.shell);
}

/// Deriving a write from the active override would copy window-only settings into the app.
#[test]
fn writers_inside_an_overridden_window_change_the_app_theme() {
    let mut app = app();
    let a = plain(&mut app, Some(config(false)));
    app.update_window(a, |_, _, cx| {
        MoonTheme::set_mode(ThemeMode::Light, cx);
        assert_eq!(cx.global::<MoonTheme>().mode, ThemeMode::Light);
        assert_eq!(
            cx.global::<MoonTheme>().config.dark.palette.shell,
            MoonPalette::GRAPHITE.shell,
            "writer copied window palette"
        );
        assert_eq!(
            cx.global::<BaseTheme>().background,
            rgba_from(MoonPalette::LIGHT.window, 1.)
        );
        assert_eq!(MoonPalette::active(cx).shell, MoonPalette::TERMINAL.shell);
        MoonTheme::global_mut(cx).metrics.hairline = 4.;
        assert_ne!(MoonTheme::global(cx).unwrap().metrics.hairline, 4.);
    })
    .unwrap();
    assert_eq!(app.read(|cx| cx.global::<MoonTheme>().metrics.hairline), 4.);
    assert_eq!(sample(&mut app, a), Sample::expected(false));
}

/// Repeat an equal setter on every render, bounding the failure if a redraw loop is introduced.
struct Reinstall(MoonThemeConfig, usize);

impl Render for Reinstall {
    /// A bad equality check must fail promptly rather than keep pumping test frames.
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        self.1 += 1;
        assert!(self.1 < 10, "equal override created a redraw loop");
        MoonTheme::set_window_config(window, Some(self.0.clone()), cx);
        Empty
    }
}

/// A refresh for an equivalent normalized configuration would keep an idle window awake.
#[test]
fn an_idle_overridden_window_draws_no_further_frames() {
    let mut app = app();
    let mut config = config(false);
    config.dark.scale.zoom = 0.;
    let handle = app
        .add_window(|window, cx| {
            MoonTheme::set_window_config(window, Some(config.clone()), cx);
            Reinstall(config.clone(), 0)
        })
        .into();
    app.run_until_parked();
    app.update(|cx| cx.set_view_render_tracking(true));
    let initial = app.frame_request_count(handle);
    config.dark.scale.zoom = 1.;
    for _ in 0..3 {
        app.update_window(handle, |_, window, cx| {
            MoonTheme::set_window_config(window, Some(config.clone()), cx);
        })
        .unwrap();
        app.run_until_parked();
    }
    assert_eq!(
        app.frame_request_count(handle),
        initial,
        "equal configuration requested a frame"
    );
    assert!(app.update(|cx| cx.take_view_render_counts()).is_empty());
}

/// Swapping globals on window entry would notify unrelated observers on every input event.
#[test]
fn entering_windows_notifies_no_theme_observers() {
    let mut app = app();
    let writes = Rc::new(Cell::new(0));
    let moon = writes.clone();
    let base = writes.clone();
    app.update(|cx| {
        cx.observe_global::<MoonTheme>(move |_| moon.set(moon.get() + 1))
            .detach();
        cx.observe_global::<BaseTheme>(move |_| base.set(base.get() + 1))
            .detach();
    });
    let a = plain(&mut app, Some(config(true)));
    let b = plain(&mut app, None);
    for handle in [a, b, a] {
        app.update_window(handle, |_, window, cx| window.draw(cx).clear())
            .unwrap();
    }
    assert_eq!(writes.get(), 0, "window entry notified a theme observer");
    app.update(|cx| MoonTheme::set_mode(ThemeMode::Light, cx));
    assert_eq!(writes.get(), 2, "both observers must receive a real write");
}

/// A stale window copy would mask the app palette and geometry after clearing the override.
#[test]
fn clearing_the_override_returns_the_window_to_the_app_theme() {
    for light in [false, true] {
        let mut app = app();
        app.update(|cx| MoonTheme::install_config(config(!light), cx));
        let handle = app
            .add_window(|window, cx| {
                let view = cx.new(|_| Empty);
                let root = Root::new(view, window, cx);
                MoonTheme::set_window_config(window, Some(config(light)), cx);
                root
            })
            .into();
        assert_eq!(sample(&mut app, handle), Sample::expected(light));
        app.update_window(handle, |_, window, cx| {
            MoonTheme::set_window_config(window, None, cx)
        })
        .unwrap();
        assert_eq!(
            sample(&mut app, handle),
            Sample::expected(!light),
            "clearing kept window state"
        );
    }
}

/// Relying on MoonRoot for sync would leave a plain window with stale rem and zoom.
#[test]
fn a_plain_root_gets_and_loses_the_override_geometry() {
    for light in [false, true] {
        let mut app = app();
        app.update(|cx| MoonTheme::install_config(config(!light), cx));
        let handle = plain(&mut app, Some(config(light)));
        assert_eq!(
            sample(&mut app, handle),
            Sample::expected(light),
            "plain root missed initial sync"
        );
        app.update_window(handle, |_, window, cx| {
            MoonTheme::set_window_config(window, None, cx)
        })
        .unwrap();
        assert_eq!(
            sample(&mut app, handle),
            Sample::expected(!light),
            "plain root retained metrics"
        );
    }
}

/// Missing the initial defer or later notifications leaves app-owned settings stale in a copy.
#[test]
fn app_owned_base_settings_reach_an_override() {
    let mut app = TestAppContext::single();
    let handle = app.update(|cx| {
        foundation::init(cx);
        let handle = cx
            .open_window(Default::default(), |window, cx| {
                MoonTheme::set_window_config(window, Some(config(true)), cx);
                cx.new(|_| Empty)
            })
            .unwrap();
        BaseTheme::global_mut(cx).scrollbar_show = ScrollbarShow::Always;
        handle.into()
    });
    let requests = app.frame_request_count(handle);
    for show in [ScrollbarShow::Always, ScrollbarShow::Hover] {
        if show == ScrollbarShow::Hover {
            app.update(|cx| BaseTheme::global_mut(cx).scrollbar_show = show);
        }
        app.update_window(handle, |_, _, cx| {
            assert_eq!(
                cx.theme().scrollbar_show,
                show,
                "base setting did not reach override"
            );
            assert_eq!(
                cx.theme().background,
                rgba_from(MoonPalette::LIGHT.window, 1.)
            );
        })
        .unwrap();
    }
    assert_eq!(
        app.frame_request_count(handle),
        requests,
        "base copy requested a frame"
    );
}

/// Losing a suspended window frame would leak the nested theme on return, error or unwind.
#[test]
fn a_nested_update_reads_each_windows_theme() {
    let mut app = app();
    let a = plain(&mut app, Some(config(false)));
    let b = plain(&mut app, Some(config(true)));
    app.update_window(a, |_, outer, cx| {
        for fail in [false, true] {
            let result = cx
                .update_window(b, |_, inner, cx| {
                    assert_eq!(
                        Sample::read(inner, cx),
                        Sample::expected(true),
                        "nested read lost window"
                    );
                    if fail { Err(()) } else { Ok(()) }
                })
                .unwrap();
            assert_eq!(result.is_err(), fail);
            assert_eq!(Sample::read(outer, cx), Sample::expected(false));
        }
        let panic = catch_unwind(AssertUnwindSafe(|| {
            let _ = cx.update_window(b, |_, _, _| panic!("inner update"));
        }));
        assert!(panic.is_err());
        assert_eq!(
            Sample::read(outer, cx),
            Sample::expected(false),
            "unwind leaked inner theme"
        );
    })
    .unwrap();
}

/// Render a cached child under a changing scope while tracking a sibling's keyed state.
struct CacheHost {
    choice: Choice,
    child: Entity<Probe>,
    creations: Rc<Cell<usize>>,
}

impl Render for CacheHost {
    /// Use a plain div in place of a disabled scope so the child's id path must stay stable.
    fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
        let creations = self.creations.clone();
        let body = div()
            .id("body")
            .child(canvas(
                move |_, window, cx| {
                    window.use_keyed_state("persistent", cx, |_, _| {
                        creations.set(creations.get() + 1);
                    });
                },
                |_, _, _, _| {},
            ))
            .child(AnyView::from(self.child.clone()).cached(StyleRefinement::default()));
        if let Some(config) = self.choice.borrow().clone() {
            MoonThemeScope::new(config).child(body).into_any_element()
        } else {
            div().child(body).into_any_element()
        }
    }
}

/// A fresh snapshot on each draw defeats caching, while ignoring a config change reuses stale colours.
#[test]
fn a_cached_view_in_a_scope_follows_a_config_change_and_is_reused_otherwise() {
    let mut app = app();
    let log = Log::default();
    let choice = Choice::default();
    let handle = app.add_window(|_, cx| CacheHost {
        choice: choice.clone(),
        child: cx.new(|_| Probe("cached", log.clone())),
        creations: Rc::default(),
    });
    app.update_window(handle.into(), |_, window, cx| {
        cx.set_view_render_tracking(true);
        for light in [false, false, true, true] {
            *choice.borrow_mut() = Some(config(light));
            window.draw(cx).clear();
            assert_eq!(
                log.last("cached").shell,
                Sample::expected(light).shell,
                "cached theme stayed stale"
            );
        }
        let counts = cx.take_view_render_counts();
        assert_eq!(
            counts
                .iter()
                .find(|(name, _)| *name == type_name::<Probe>())
                .map(|(_, count)| *count),
            Some(2),
            "unchanged scope invalidated cache"
        );
    })
    .unwrap();
}

/// A plain view that changes theme once during render or in a bounds observer.
struct Switching {
    pending: Rc<Cell<bool>>,
    samples: Rc<RefCell<Vec<Sample>>>,
}

impl Render for Switching {
    /// Record after the write so a mix of old and new values cannot pass.
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        if self.pending.replace(false) {
            MoonTheme::set_window_config(window, Some(config(true)), cx);
        }
        let mut samples = self.samples.borrow_mut();
        assert!(samples.len() < 8, "window theme never settled");
        samples.push(Sample::read(window, cx));
        Empty
    }
}

/// Drive the first draw explicitly. Only the two-draw case bypasses the update boundary.
fn switch_during_draw(observer: bool, explicit: bool) -> Vec<Sample> {
    let mut app = app();
    let pending = Rc::new(Cell::new(false));
    let samples = Rc::new(RefCell::new(Vec::new()));
    let handle = app.add_window(|window, cx| {
        if observer {
            cx.observe_window_bounds(window, |_, window, cx| {
                if window.content_zoom() == 1.25 {
                    MoonTheme::set_window_config(window, Some(config(true)), cx);
                }
            })
            .detach();
        }
        Switching {
            pending: pending.clone(),
            samples: samples.clone(),
        }
    });
    app.update_window(handle.into(), |_, window, cx| {
        samples.borrow_mut().clear();
        MoonTheme::set_window_config(window, Some(config(false)), cx);
        pending.set(!observer);
        window.draw(cx).clear();
        if explicit {
            window.draw(cx).clear();
            assert_eq!(
                samples.borrow().as_slice(),
                [Sample::expected(false), Sample::expected(true)],
                "two draws split theme and geometry"
            );
        }
    })
    .unwrap();
    samples.borrow().clone()
}

/// Deferring metric synchronization would leave the next explicit draw on the old geometry.
#[test]
fn explicit_draws_switch_all_theme_metrics_before_effects_flush() {
    switch_during_draw(false, true);
}

/// A zoom observer must not change the active draw or lose the next one.
#[test]
fn bounds_observer_switches_only_the_next_complete_draw() {
    assert_eq!(
        switch_during_draw(true, false),
        [Sample::expected(false), Sample::expected(true)],
        "observer changed or lost a draw"
    );
}

/// Losing the repaint after a render-time write would leave the new theme invisible until input.
#[test]
fn render_time_override_requests_its_own_complete_draw() {
    assert_eq!(
        switch_during_draw(false, false),
        [Sample::expected(false), Sample::expected(true)],
        "render-time override missed its redraw"
    );
}

/// A padded control whose theme boundary can change during one hover.
struct HoverControl {
    key: Rc<Cell<Option<&'static str>>>,
    light: bool,
    log: Log,
}

impl Render for HoverControl {
    /// Keep the host id and geometry fixed as the surrounding scope changes.
    fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
        let log = self.log.clone();
        let control = div()
            .id("padded")
            .debug_selector(|| "padded".into())
            .relative()
            .flex()
            .justify_start()
            .pl(px(16.))
            .w(px(80.))
            .h(px(44.))
            .managed_tooltip(move |_, cx| cx.new(|_| Probe("padded-tip", log.clone())).into());
        match self.key.get() {
            Some(key) => MoonThemeScope::new(config(self.light))
                .id(key)
                .child(control)
                .into_any_element(),
            None => control.into_any_element(),
        }
    }
}

/// Open at unit zoom so distances from the control edges are in platform coordinates.
fn hover_control(light: bool, key: Rc<Cell<Option<&'static str>>>) -> (VisualTestContext, Log) {
    let mut app = app();
    let log = Log::default();
    let handle = app.add_window(|window, cx| {
        MoonTheme::set_window_config(window, Some(config(!light).with_zoom(1.)), cx);
        let view = cx.new(|_| HoverControl {
            key,
            light,
            log: log.clone(),
        });
        Root::new(view, window, cx).bordered(false)
    });
    (VisualTestContext::from_window(handle.into(), &app), log)
}

/// Leave immediately after replacing the scope, with no intermediate movement inside it.
fn leave_after_scope_change(from: Option<&'static str>, to: Option<&'static str>, visible: bool) {
    for light in [false, true] {
        let key = Rc::new(Cell::new(from));
        let (mut cx, log) = hover_control(light, key.clone());
        hover(&mut cx, "padded");
        if visible {
            show_tip(&mut cx, "padded-tip");
        }
        key.set(to);
        cx.update(|window, _| window.refresh());
        cx.run_until_parked();
        cx.simulate_mouse_move(point(px(300.), px(300.)), None, Modifiers::default());
        cx.run_until_parked();
        cx.dispatcher.advance_clock(Duration::from_secs(1));
        cx.run_until_parked();
        if !visible {
            assert!(
                log.0.borrow().is_empty(),
                "pending tooltip opened after leave"
            );
        }
        assert!(
            cx.debug_bounds("padded-tip").is_none(),
            "visible tooltip survived leave"
        );
    }
}

/// Losing the host hover on scope insertion would strand a visible tooltip on exit.
#[test]
fn visible_tooltip_closes_after_scope_insertion_or_removal() {
    leave_after_scope_change(Some("old"), None, true);
    leave_after_scope_change(None, Some("new"), true);
}

/// Losing the running timer on scope insertion would let a tooltip open after exit.
#[test]
fn pending_tooltip_cancels_after_scope_insertion_or_removal() {
    leave_after_scope_change(Some("old"), None, false);
    leave_after_scope_change(None, Some("new"), false);
}

/// Starting a replacement cell idle would ignore the visible tooltip's first leave.
#[test]
fn visible_tooltip_closes_after_scope_key_change() {
    leave_after_scope_change(Some("old"), Some("new"), true);
}

/// A new scope key must not leave the old trigger's delayed show armed.
#[test]
fn pending_tooltip_cancels_after_scope_key_change() {
    leave_after_scope_change(Some("old"), Some("new"), false);
}

/// Probe either side independently so a previous hover cannot affect the result.
fn check_padded_trigger(inside: bool) {
    for light in [false, true] {
        let (mut cx, log) = hover_control(light, Rc::new(Cell::new(Some("scope"))));
        let centre = target(&mut cx, "padded");
        let bounds = cx.debug_bounds("padded").unwrap();
        let x = if inside {
            bounds.origin.x
        } else {
            bounds.right()
        } + px(4.);
        cx.simulate_mouse_move(point(x, centre.y), None, Modifiers::default());
        cx.run_until_parked();
        cx.dispatcher.advance_clock(Duration::from_secs(1));
        cx.run_until_parked();
        assert_eq!(
            cx.debug_bounds("padded-tip").is_some(),
            inside,
            "wrong tooltip hit area"
        );
        if inside {
            assert_eq!(log.last("padded-tip").shell, Sample::expected(light).shell);
        }
    }
}

/// Using the content origin for hover would leave the leading padding unresponsive.
#[test]
fn scoped_tooltip_includes_left_padding() {
    check_padded_trigger(true);
}

/// A full-width hitbox offset by padding would trigger over the next control.
#[test]
fn scoped_tooltip_excludes_space_past_right_edge() {
    check_padded_trigger(false);
}

/// Change row identity and scope identity independently during a single hover.
#[derive(Clone, Copy, PartialEq)]
enum HoverLayout {
    Plain,
    Scoped,
    Replacement,
    CoveredSibling,
    SmallerRem,
}

/// Rows share a leaf id so only the full host path distinguishes their tooltips.
struct HoverRows {
    layout: Rc<Cell<HoverLayout>>,
    light: bool,
    log: Log,
}

impl Render for HoverRows {
    /// Paint the owner last so a newly mounted row behind it cannot receive hover.
    fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
        let row = |name: &'static str, tip: &'static str| {
            let log = self.log.clone();
            div().id(name).absolute().inset_0().size_full().child(
                div()
                    .id("value")
                    .debug_selector(move || name.into())
                    .relative()
                    .size_full()
                    .occlude()
                    .managed_tooltip(move |_, cx| cx.new(|_| Probe(tip, log.clone())).into()),
            )
        };
        let layout = self.layout.get();
        let mut rows = div().relative().w(gpui::rems(6.)).h(px(44.));
        if matches!(
            layout,
            HoverLayout::Replacement | HoverLayout::CoveredSibling
        ) {
            rows = rows.child(row("other-row", "other-tip"));
        }
        if layout != HoverLayout::Replacement {
            rows = rows.child(row("owner-row", "owner-tip"));
        }
        if layout == HoverLayout::Plain {
            return rows.into_any_element();
        }
        let (key, delta) = if layout == HoverLayout::SmallerRem {
            ("small", 0.)
        } else {
            ("large", 8.)
        };
        MoonThemeScope::new(config(self.light).with_font_delta(delta))
            .id(key)
            .child(rows)
            .into_any_element()
    }
}

/// Start with equal row sizes in the plain and scoped cases at unit zoom.
fn hover_rows(light: bool, layout: Rc<Cell<HoverLayout>>) -> (VisualTestContext, Log) {
    let mut app = app();
    let log = Log::default();
    let handle = app.add_window(|window, cx| {
        let large = config(light).with_font_delta(8.).with_zoom(1.);
        MoonTheme::set_window_config(window, Some(large), cx);
        let view = cx.new(|_| HoverRows {
            layout,
            light,
            log: log.clone(),
        });
        Root::new(view, window, cx).bordered(false)
    });
    (VisualTestContext::from_window(handle.into(), &app), log)
}

/// Mount a different row over the entry point before the next mouse event.
fn mount_during_hover(next: HoverLayout, light: bool) -> VisualTestContext {
    let layout = Rc::new(Cell::new(HoverLayout::Scoped));
    let (mut cx, _) = hover_rows(light, layout.clone());
    let start = target(&mut cx, "owner-row");
    cx.simulate_mouse_move(start, None, Modifiers::default());
    cx.run_until_parked();
    show_tip(&mut cx, "owner-tip");
    layout.set(next);
    cx.update(|window, _| window.refresh());
    cx.run_until_parked();
    let other = cx.debug_bounds("other-row").unwrap();
    let moved = point(start.x + px(2.), start.y);
    assert!(other.contains(&start) && other.contains(&moved));
    if next == HoverLayout::CoveredSibling {
        assert!(cx.debug_bounds("owner-row").unwrap().contains(&moved));
    } else {
        assert!(cx.debug_bounds("owner-row").is_none());
    }
    cx.simulate_mouse_move(moved, None, Modifiers::default());
    cx.run_until_parked();
    cx.dispatcher.advance_clock(Duration::from_secs(1));
    cx.run_until_parked();
    cx
}

/// Adopting by position suppresses the replacement row's enter and leaves stale text.
#[test]
fn tooltip_owner_changes_when_a_row_is_replaced() {
    for light in [false, true] {
        let mut cx = mount_during_hover(HoverLayout::Replacement, light);
        assert!(
            cx.debug_bounds("other-tip").is_some(),
            "replacement row never showed its tooltip"
        );
        assert!(cx.debug_bounds("owner-tip").is_none());
    }
}

/// A covered row that adopts by position sends a spurious leave for the visible owner.
#[test]
fn tooltip_owner_survives_a_covered_row_mounting() {
    for light in [false, true] {
        let mut cx = mount_during_hover(HoverLayout::CoveredSibling, light);
        assert!(
            cx.debug_bounds("owner-tip").is_some(),
            "covered row dismissed the owner"
        );
        assert!(cx.debug_bounds("other-tip").is_none());
    }
}

/// Start near the right edge, then shrink the same host past the entry point.
fn shrink_during_hover(initial: HoverLayout, visible: bool, leave: bool) {
    for light in [false, true] {
        let layout = Rc::new(Cell::new(initial));
        let (mut cx, log) = hover_rows(light, layout.clone());
        let centre = target(&mut cx, "owner-row");
        let before = cx.debug_bounds("owner-row").unwrap();
        let entry = point(before.right() - px(2.), centre.y);
        assert!(before.contains(&entry));
        cx.simulate_mouse_move(entry, None, Modifiers::default());
        cx.run_until_parked();
        if visible {
            show_tip(&mut cx, "owner-tip");
        }
        layout.set(HoverLayout::SmallerRem);
        cx.update(|window, _| window.refresh());
        cx.run_until_parked();
        let after = cx.debug_bounds("owner-row").unwrap();
        assert!(after.size.width < before.size.width && !after.contains(&entry));
        if !leave {
            show_tip(&mut cx, "owner-tip");
            continue;
        }
        cx.simulate_mouse_move(
            point(before.right() + px(4.), centre.y),
            None,
            Modifiers::default(),
        );
        cx.run_until_parked();
        cx.dispatcher.advance_clock(Duration::from_secs(1));
        cx.run_until_parked();
        if !visible {
            assert!(
                log.0.borrow().is_empty(),
                "delayed tooltip opened after shrink and leave"
            );
        }
        assert!(
            cx.debug_bounds("owner-tip").is_none(),
            "visible tooltip survived shrink and leave"
        );
    }
}

/// Losing the host during scope insertion would strand its visible tooltip.
#[test]
fn tooltip_owner_closes_after_insertion_shrinks_the_row() {
    shrink_during_hover(HoverLayout::Plain, true, true);
}

/// Losing the host during a scope key change would strand its visible tooltip.
#[test]
fn tooltip_owner_closes_after_rekey_shrinks_the_row() {
    shrink_during_hover(HoverLayout::Scoped, true, true);
}

/// The first leave after insertion must cancel the old host's timer even outside the new box.
#[test]
fn tooltip_owner_cancels_after_insertion_shrinks_the_row() {
    shrink_during_hover(HoverLayout::Plain, false, true);
}

/// The first leave after rekeying must cancel the previous scope's timer.
#[test]
fn tooltip_owner_cancels_after_rekey_shrinks_the_row() {
    shrink_during_hover(HoverLayout::Scoped, false, true);
}

/// A missed initial enter or a cancelled timer on redraw would mask both pending failures.
#[test]
fn tooltip_owner_still_opens_without_a_leave_after_shrink() {
    for initial in [HoverLayout::Plain, HoverLayout::Scoped] {
        shrink_during_hover(initial, false, false);
    }
}

/// Siblings sharing a call site can rebuild snapshots, but a tooltip must still settle.
struct TooltipPair {
    shared_trigger: bool,
    log: Log,
    frames: usize,
}

impl Render for TooltipPair {
    /// Bound the repaint failure even if effect delivery never reaches idle.
    fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
        self.frames += 1;
        assert!(self.frames < 32, "sibling tooltip repaint loop");
        let mut row = div().flex().gap(px(24.));
        for (light, label) in [(false, "left"), (true, "right")] {
            let log = self.log.clone();
            let mut scope = MoonThemeScope::new(config(light));
            if self.shared_trigger {
                scope = scope.id(label);
            }
            row = row.child(
                scope.child(
                    div()
                        .id(if self.shared_trigger { "same" } else { label })
                        .debug_selector(move || label.to_owned())
                        .relative()
                        .size(px(44.))
                        .managed_tooltip(move |_, cx| {
                            cx.new(|_| Probe("pair-tip", log.clone())).into()
                        }),
                ),
            );
        }
        row
    }
}

/// Hover each trigger independently and require an idle window after the animation.
fn check_sibling_tooltips(shared_trigger: bool) {
    for (selector, light) in [("left", false), ("right", true)] {
        let mut app = app();
        let log = Log::default();
        let handle = app.add_window(|window, cx| {
            let pair = cx.new(|_| TooltipPair {
                shared_trigger,
                log: log.clone(),
                frames: 0,
            });
            Root::new(pair, window, cx).bordered(false)
        });
        let mut cx = VisualTestContext::from_window(handle.into(), &app);
        hover(&mut cx, selector);
        show_tip(&mut cx, "pair-tip");
        cx.dispatcher.advance_clock(Duration::from_secs(1));
        cx.simulate_frame();
        assert_eq!(
            log.last("pair-tip").shell,
            Sample::expected(light).shell,
            "wrong sibling tooltip"
        );
        let requests = app.frame_request_count(handle.into());
        for _ in 0..3 {
            cx.update(|_, _| {});
        }
        assert_eq!(
            app.frame_request_count(handle.into()),
            requests,
            "tooltip did not settle"
        );
        // Moving straight across can deliver the second enter before the first leave.
        hover(&mut cx, if light { "left" } else { "right" });
        show_tip(&mut cx, "pair-tip");
        assert_eq!(
            log.last("pair-tip").shell,
            Sample::expected(!light).shell,
            "previous trigger cancelled its sibling"
        );
        cx.simulate_mouse_move(point(px(300.), px(300.)), None, Modifiers::default());
        cx.run_until_parked();
        cx.dispatcher.advance_clock(Duration::from_secs(1));
        cx.run_until_parked();
        assert!(
            cx.debug_bounds("pair-tip").is_none(),
            "tooltip stuck on exit"
        );
    }
}

/// A fresh but equivalent snapshot on each draw must not sustain the tooltip animation.
#[test]
fn sibling_tooltips_settle_without_explicit_scope_ids() {
    check_sibling_tooltips(false);
}

/// Two keyed scopes can contain the same child id without sharing tooltip colours.
#[test]
fn sibling_tooltips_keep_their_own_scope_with_matching_child_ids() {
    check_sibling_tooltips(true);
}

/// A scoped trigger with a focused sibling outside it and a real platform input.
struct Interaction {
    focus: FocusHandle,
    log: Log,
    validate: Rc<Cell<Option<u32>>>,
}

impl Render for Interaction {
    /// Register text, key, menu and root-layer probes on the same pair of themes.
    fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
        let validate = self.validate.clone();
        let key = self.log.clone();
        let focus = self.focus.clone();
        let menu = self.log.clone();
        let layers = self.log.clone();
        let trigger =
            |id: &'static str| div().id(id).debug_selector(move || id.into()).size(px(44.));
        div()
            .size_full()
            .child(
                div()
                    .track_focus(&self.focus)
                    .on_key_down(move |_, window, cx| {
                        key.record("key", "event", window, cx);
                    }),
            )
            .child(
                MoonThemeScope::new(config(true)).child(
                    div()
                        .flex()
                        .gap(px(16.))
                        .child(div().debug_selector(|| "field".into()).w(px(200.)).child(
                            MoonInput::new("validation").validate(move |value, cx| {
                                if !value.is_empty() {
                                    validate.set(Some(MoonTheme::active_tokens(cx).palette.shell));
                                }
                                true
                            }),
                        ))
                        .child(trigger("send").on_click(move |_, window, cx| {
                            focus.focus(window, cx);
                            window.dispatch_keystroke(Keystroke::parse("a").unwrap(), cx);
                        }))
                        .child(trigger("open").on_click(move |_, window, cx| {
                            let log = menu.clone();
                            window.open_context_menu(cx, move |window, cx| {
                                log.record("builder", "build", window, cx);
                                cx.new(|_| Probe("body", log.clone())).into_any_element()
                            });
                        }))
                        .child(trigger("layers").on_click(move |_, window, cx| {
                            layers.record("origin", "event", window, cx);
                            let dialog_log = layers.clone();
                            window.open_dialog(cx, move |dialog, window, cx| {
                                dialog_log.record("dialog-build", "build", window, cx);
                                dialog.child(cx.new(|_| Probe("dialog", dialog_log.clone())))
                            });
                            let sheet_log = layers.clone();
                            window.open_sheet(cx, move |sheet, window, cx| {
                                sheet_log.record("sheet-build", "build", window, cx);
                                sheet.child(cx.new(|_| Probe("sheet", sheet_log.clone())))
                            });
                            let note_log = layers.clone();
                            window.push_notification(
                                Notification::new().autohide(false).content(
                                    move |_, window, cx| {
                                        note_log.record("note-build", "build", window, cx);
                                        cx.new(|_| Probe("note", note_log.clone()))
                                            .into_any_element()
                                    },
                                ),
                                cx,
                            );
                        })),
                ),
            )
    }
}

/// Click one probe in a light scope, dark window and graphite app.
fn interact(selector: &'static str) -> (VisualTestContext, Log, Rc<Cell<Option<u32>>>) {
    let mut app = app();
    let log = Log::default();
    let validate = Rc::new(Cell::new(None));
    let handle = app.add_window(|window, cx| {
        MoonTheme::set_window_config(window, Some(config(false)), cx);
        let view = cx.new(|cx| Interaction {
            focus: cx.focus_handle(),
            log: log.clone(),
            validate: validate.clone(),
        });
        Root::new(view, window, cx).bordered(false)
    });
    let mut cx = VisualTestContext::from_window(handle.into(), &app);
    let at = target(&mut cx, selector);
    cx.simulate_mouse_move(at, None, Modifiers::default());
    cx.simulate_click(at, Modifiers::default());
    (cx, log, validate)
}

/// A platform input handler that drops its paint scope would validate with the dark tokens.
#[test]
fn platform_text_entry_validates_in_the_input_scope() {
    let (mut cx, _, validate) = interact("field");
    validate.set(None);
    cx.simulate_keystrokes("a");
    assert_eq!(
        validate.get(),
        Some(MoonPalette::LIGHT.shell),
        "validator missed input scope"
    );
}

/// A nested keystroke must start at the window even when a scoped control sends it.
#[test]
fn a_scoped_click_dispatches_a_key_to_the_unscoped_sibling() {
    let (_, log, _) = interact("send");
    assert_eq!(
        log.last("key"),
        Sample::expected(false),
        "key inherited sender scope"
    );
}

/// A retained menu must rebase both its eager builder and its child onto current window metrics.
#[test]
fn an_open_scoped_menu_follows_the_window_zoom() {
    let (mut cx, log, _) = interact("open");
    target(&mut cx, "body");
    assert_eq!(log.last("builder"), Sample::scoped(true));
    log.0.borrow_mut().clear();
    cx.update(|window, cx| {
        MoonTheme::set_window_config(window, Some(config(false).with_zoom(2.)), cx);
    });
    let expected = Sample {
        zoom: 2.,
        applied: 2.,
        ..Sample::scoped(true)
    };
    assert_eq!(
        log.last("builder"),
        expected,
        "menu builder kept opening zoom"
    );
    log.check("body", expected);
}

/// Refreshing a retained menu only for zoom would freeze its app-owned scrollbar policy.
#[test]
fn an_open_scoped_menu_follows_the_base_revision() {
    for light in [false, true] {
        let mut app = app();
        app.update(|cx| BaseTheme::global_mut(cx).scrollbar_show = ScrollbarShow::Always);
        let (mut cx, _) = surface(&mut app, !light, Default::default());
        let painted = Rc::new(Cell::new(None));
        cx.update(|window, cx| {
            let local = config(light).with_zoom(MoonTheme::content_zoom(cx));
            let theme =
                super::ThemeOverride::new(MoonTheme::from_config(local), Some("menu".into()), cx);
            let painted = painted.clone();
            window.with_ambient(Rc::new(theme), cx, |window, cx| {
                window.open_context_menu(cx, move |_, _| {
                    let painted = painted.clone();
                    canvas(
                        |_, _, _| {},
                        move |_, _, _, cx| {
                            painted.set(Some((
                                MoonPalette::active(cx).shell,
                                cx.theme().scrollbar_show,
                            )));
                        },
                    )
                    .size(px(30.))
                    .into_any_element()
                });
            });
        });
        let shell = Sample::expected(light).shell;
        cx.run_until_parked();
        assert_eq!(painted.take(), Some((shell, ScrollbarShow::Always)));
        app.update(|cx| BaseTheme::global_mut(cx).scrollbar_show = ScrollbarShow::Hover);
        cx.update(|window, _| window.refresh());
        cx.run_until_parked();
        assert_eq!(
            painted.get(),
            Some((shell, ScrollbarShow::Hover)),
            "menu body kept opening base settings"
        );
    }
}

/// A plain root cannot correct the rem size if clearing uses Moon tokens over the base theme.
#[test]
fn clearing_uses_the_installed_base_font_size_on_a_plain_root() {
    let mut app = app();
    app.update(|cx| BaseTheme::global_mut(cx).font_size = px(23.));
    let handle = plain(&mut app, Some(config(false)));
    app.update_window(handle, |_, window, cx| {
        MoonTheme::set_window_config(window, None, cx)
    })
    .unwrap();
    assert_eq!(
        sample(&mut app, handle).rem,
        px(23.),
        "clear ignored the app base font"
    );
}

/// A non-finite value on the unused side must not keep scheduling equal overrides.
#[test]
fn inactive_nan_does_not_keep_an_overridden_window_awake() {
    let mut app = app();
    let mut theme = config(false);
    theme.light.scale.font = f32::NAN;
    let handle = app.add_window(|window, cx| {
        MoonTheme::set_window_config(window, Some(theme.clone()), cx);
        Reinstall(theme.clone(), 0)
    });
    let before = app.frame_request_count(handle.into());
    handle
        .update(&mut app, |_, window, cx| {
            MoonTheme::set_window_config(window, Some(theme), cx)
        })
        .unwrap();
    assert_eq!(
        app.frame_request_count(handle.into()),
        before,
        "NaN caused a redundant refresh"
    );
}

/// Both local zoom fields are ignored, even when they change or contain NaN.
#[test]
fn discarded_scope_zoom_keeps_a_cached_child() {
    let mut app = app();
    let mut theme = config(false);
    theme.light.scale.zoom = f32::NAN;
    let choice = Rc::new(RefCell::new(Some(theme.clone())));
    let log = Log::default();
    let handle = app.add_window(|_, cx| CacheHost {
        choice: choice.clone(),
        child: cx.new(|_| Probe("cached", log.clone())),
        creations: Rc::default(),
    });
    app.update_window(handle.into(), |_, window, cx| {
        log.0.borrow_mut().clear();
        window.draw(cx).clear();
        theme.dark.scale.zoom = 3.;
        *choice.borrow_mut() = Some(theme);
        window.draw(cx).clear();
        assert!(
            log.0.borrow().is_empty(),
            "discarded scope zoom invalidated cache"
        );
    })
    .unwrap();
}

/// Capturing the trigger for root-owned layers would leak its light palette into a dark window.
#[test]
fn root_owned_layers_keep_the_window_palette_after_a_scoped_click() {
    let (mut cx, log, _) = interact("layers");
    assert_eq!(log.last("origin").shell, MoonPalette::LIGHT.shell);
    for (builder, body) in [
        ("dialog-build", "dialog"),
        ("sheet-build", "sheet"),
        ("note-build", "note"),
    ] {
        target(&mut cx, body);
        assert_eq!(
            log.last(builder).shell,
            MoonPalette::TERMINAL.shell,
            "{builder} lost the window palette"
        );
        assert_eq!(
            log.last(body).shell,
            MoonPalette::TERMINAL.shell,
            "{body} lost the window palette"
        );
    }
}

/// Giving the scope itself an element id would discard keyed child state on each toggle.
#[test]
fn toggling_a_scope_keeps_its_childs_element_state() {
    let mut app = app();
    let choice = Choice::default();
    let creations = Rc::new(Cell::new(0));
    let handle = app.add_window(|_, cx| CacheHost {
        choice: choice.clone(),
        child: cx.new(|_| Probe("cached", Log::default())),
        creations: creations.clone(),
    });
    app.update_window(handle.into(), |_, window, cx| {
        for value in [Some(config(true)), None, Some(config(false))] {
            *choice.borrow_mut() = value;
            window.draw(cx).clear();
        }
    })
    .unwrap();
    assert_eq!(creations.get(), 1, "scope toggle reset child state");
}
