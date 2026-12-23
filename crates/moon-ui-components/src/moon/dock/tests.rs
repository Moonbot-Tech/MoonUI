//! Regression coverage for dock panel contracts and structural moves.

use std::{
    cell::{Cell, RefCell},
    collections::HashMap,
    rc::Rc,
};

use gpui::{
    AppContext as _, Bounds, Context, Entity, EventEmitter, InteractiveElement as _,
    IntoElement as _, Modifiers, ParentElement as _, SharedString, Styled as _, VisualTestContext,
    WeakEntity, Window, div, point, px, size,
};

use super::{
    DOCK_TILE_MIN_H, DockArea, DockEvent, DockItem, DockNamedLayout, DockPanelControlTooltips,
    DockRoot, DockSplitPlacement, DockTopologyByName, DockTopologyNode, DockTopologySide,
    MoonDockPanel, MoonTabPanelRuntimeState, Panel, PanelEvent, PanelView, TabPanel, TileMeta,
    close_control_shown, tab_interaction_policy,
    tab_panel::{tab_header_height, zoom_control},
};
use crate::moon::{MoonBackgroundPolicy, MoonThemeTokens};

/// Build a minimal panel for dock-structure tests.
fn panel(name: &'static str) -> Rc<dyn PanelView> {
    Rc::new(MoonDockPanel::new(name, name, |_, _| {
        div().into_any_element()
    }))
}

/// Empty render host that supplies a real GPUI window to panel-contract tests.
struct DockTestHarness;

impl gpui::Render for DockTestHarness {
    /// Render the empty host used only to access a test window.
    fn render(
        &mut self,
        _window: &mut gpui::Window,
        _cx: &mut gpui::Context<Self>,
    ) -> impl gpui::IntoElement {
        div()
    }
}

/// Render host that exposes a live dock to pointer-driven activation tests.
struct DockEntityHarness {
    dock: Entity<DockArea>,
}

impl gpui::Render for DockEntityHarness {
    /// Render the configured dock across the full test window.
    fn render(
        &mut self,
        _window: &mut gpui::Window,
        _cx: &mut gpui::Context<Self>,
    ) -> impl gpui::IntoElement {
        div().size_full().child(self.dock.clone())
    }
}

/// Observable activation and lifecycle state for one test panel.
#[derive(Default)]
struct PanelProbe {
    active: Cell<bool>,
    active_calls: Cell<usize>,
    zoomed: Cell<bool>,
    zoom_calls: Cell<usize>,
    added_calls: Cell<usize>,
    removed_calls: Cell<usize>,
    removed_while_zoomed: Cell<bool>,
}

/// Minimal entity-backed panel that records dock lifecycle transitions.
struct TrackingPanel {
    name: &'static str,
    probe: Rc<PanelProbe>,
}

impl EventEmitter<PanelEvent> for TrackingPanel {}

impl gpui::Render for TrackingPanel {
    /// Render an empty surface because these tests exercise dock state rather than pixels.
    fn render(&mut self, _window: &mut Window, _cx: &mut Context<Self>) -> impl gpui::IntoElement {
        div()
    }
}

impl Panel for TrackingPanel {
    /// Return the stable registry name used by named dock APIs.
    fn panel_name(&self) -> &'static str {
        self.name
    }

    /// Keep the visible name distinct from the stable key in overflow tests.
    fn tab_name(&self, _cx: &gpui::App) -> Option<SharedString> {
        Some(format!("{} tab", self.name).into())
    }

    /// Record the active edge announced by the dock.
    fn set_active(&mut self, active: bool, _window: &mut Window, _cx: &mut Context<Self>) {
        self.probe.active.set(active);
        self.probe
            .active_calls
            .set(self.probe.active_calls.get() + 1);
    }

    /// Record the zoom edge announced by live layout replacement.
    fn set_zoomed(&mut self, zoomed: bool, _window: &mut Window, _cx: &mut Context<Self>) {
        self.probe.zoomed.set(zoomed);
        self.probe.zoom_calls.set(self.probe.zoom_calls.get() + 1);
    }

    /// Record the initial dock ownership callback.
    fn on_added_to(
        &mut self,
        _dock_area: WeakEntity<DockArea>,
        _window: &mut Window,
        _cx: &mut Context<Self>,
    ) {
        self.probe.added_calls.set(self.probe.added_calls.get() + 1);
    }

    /// Record destructive removal callbacks that live layout transforms must avoid.
    fn on_removed(&mut self, _window: &mut Window, _cx: &mut Context<Self>) {
        self.probe.removed_while_zoomed.set(self.probe.zoomed.get());
        self.probe
            .removed_calls
            .set(self.probe.removed_calls.get() + 1);
    }
}

/// Create an entity-backed panel view with externally readable lifecycle state.
fn tracking_panel(
    name: &'static str,
    probe: Rc<PanelProbe>,
    cx: &mut gpui::App,
) -> Rc<dyn PanelView> {
    Rc::new(cx.new(|_| TrackingPanel { name, probe }))
}

/// Root view that reconstructs one standalone `TabPanel` on every render.
struct StandaloneTabHarness {
    first: Rc<dyn PanelView>,
    second: Rc<dyn PanelView>,
}

impl gpui::Render for StandaloneTabHarness {
    /// Render the standalone tab group without a dock-owned topology.
    fn render(&mut self, _window: &mut Window, _cx: &mut Context<Self>) -> impl gpui::IntoElement {
        TabPanel::new(
            "standalone-tabs",
            vec![self.first.clone(), self.second.clone()],
        )
        .show_panel_controls(false)
    }
}

/// Panel with a separate overflow title and a configurable inline label.
struct CustomTitlePanel(&'static str);

impl EventEmitter<PanelEvent> for CustomTitlePanel {}

impl gpui::Render for CustomTitlePanel {
    /// Leave the body empty so only the header and menu contribute text.
    fn render(&mut self, _window: &mut Window, _cx: &mut Context<Self>) -> impl gpui::IntoElement {
        div()
    }
}

impl Panel for CustomTitlePanel {
    /// Return the persistence key, distinct from the menu label.
    fn panel_name(&self) -> &'static str {
        "custom"
    }

    /// Return the inline label, including an explicit empty override.
    fn tab_name(&self, _cx: &gpui::App) -> Option<SharedString> {
        Some(self.0.into())
    }

    /// Provide a readable name for the checked row in the menu.
    fn overflow_label(&self, _cx: &gpui::App) -> Option<SharedString> {
        Some("Summary".into())
    }
}

/// Record the dock's shaped strings while retaining deterministic headless font metrics.
#[derive(Default)]
struct MenuTextRecorder(std::sync::Mutex<Vec<String>>);

impl gpui::PlatformTextSystem for MenuTextRecorder {
    /// Ignore font bytes just as GPUI's headless text system does.
    fn add_fonts(&self, fonts: Vec<std::borrow::Cow<'static, [u8]>>) -> gpui::Result<()> {
        gpui::NoopTextSystem.add_fonts(fonts)
    }

    /// Expose the headless font inventory.
    fn all_font_names(&self) -> Vec<String> {
        gpui::NoopTextSystem.all_font_names()
    }

    /// Resolve fonts to the headless font ID.
    fn font_id(&self, font: &gpui::Font) -> gpui::Result<gpui::FontId> {
        gpui::NoopTextSystem.font_id(font)
    }

    /// Use GPUI's deterministic headless font metrics.
    fn font_metrics(&self, font: gpui::FontId) -> gpui::FontMetrics {
        gpui::NoopTextSystem.font_metrics(font)
    }

    /// Use GPUI's headless glyph bounds.
    fn typographic_bounds(
        &self,
        font: gpui::FontId,
        glyph: gpui::GlyphId,
    ) -> gpui::Result<gpui::Bounds<f32>> {
        gpui::NoopTextSystem.typographic_bounds(font, glyph)
    }

    /// Use GPUI's headless glyph advance.
    fn advance(&self, font: gpui::FontId, glyph: gpui::GlyphId) -> gpui::Result<gpui::Size<f32>> {
        gpui::NoopTextSystem.advance(font, glyph)
    }

    /// Map characters to GPUI's headless glyph IDs.
    fn glyph_for_char(&self, font: gpui::FontId, ch: char) -> Option<gpui::GlyphId> {
        gpui::NoopTextSystem.glyph_for_char(font, ch)
    }

    /// Keep the renderer headless.
    fn glyph_raster_bounds(
        &self,
        params: &gpui::RenderGlyphParams,
    ) -> gpui::Result<gpui::Bounds<gpui::DevicePixels>> {
        gpui::NoopTextSystem.glyph_raster_bounds(params)
    }

    /// Delegate rasterization to GPUI's headless backend.
    fn rasterize_glyph(
        &self,
        params: &gpui::RenderGlyphParams,
        bounds: gpui::Bounds<gpui::DevicePixels>,
    ) -> gpui::Result<(gpui::Size<gpui::DevicePixels>, Vec<u8>)> {
        gpui::NoopTextSystem.rasterize_glyph(params, bounds)
    }

    /// Record text as GPUI shapes it so opening the menu reveals the actual row labels.
    fn layout_line(
        &self,
        text: &str,
        size: gpui::Pixels,
        runs: &[gpui::FontRun],
    ) -> gpui::LineLayout {
        self.0.lock().unwrap().push(text.to_owned());
        gpui::NoopTextSystem.layout_line(text, size, runs)
    }

    /// Use GPUI's headless rendering mode.
    fn recommended_rendering_mode(
        &self,
        font: gpui::FontId,
        size: gpui::Pixels,
    ) -> gpui::TextRenderingMode {
        gpui::NoopTextSystem.recommended_rendering_mode(font, size)
    }
}

/// Catches reusing the empty inline label for the checked overflow row or falling back to
/// the registry key instead of the ordinary panel's tab name.
#[test]
fn dock_overflow_shows_custom_and_default_labels_only_where_expected() {
    for config in [
        MoonThemeConfig::moon_terminal(),
        MoonThemeConfig::moon_light(),
    ] {
        let recorder = Arc::new(MenuTextRecorder::default());
        let mut app = gpui::TestApp::with_text_system(recorder.clone());
        app.update(crate::init);
        app.update(|cx| MoonTheme::install_config(config, cx));
        let mut window = app.open_window(|_, cx| StandaloneTabHarness {
            first: Rc::new(cx.new(|_| CustomTitlePanel(""))),
            second: tracking_panel("Notes", Rc::default(), cx),
        });
        window.draw();
        {
            let mut labels = recorder.0.lock().unwrap();
            assert!(
                labels.iter().any(|label| label == "NOTES TAB"),
                "{labels:?}"
            );
            assert!(
                !labels
                    .iter()
                    .any(|label| label.eq_ignore_ascii_case("Summary"))
            );
            labels.clear();
        }
        // With panel controls hidden, the chevron is the last control in the header.
        let chevron = window.update(|_, window, cx| {
            let half = px(tab_header_height(&MoonTheme::active_tokens(cx)) / 2.0);
            point(window.viewport_size().width - half, half)
        });
        window.simulate_click(chevron, gpui::MouseButton::Left);
        window.draw();
        let labels = recorder.0.lock().unwrap();
        assert!(
            labels.iter().any(|label| label == "Notes tab"),
            "{labels:?}"
        );
        assert!(labels.iter().any(|label| label == "Summary"), "{labels:?}");
    }
}

/// Catches disconnecting any `dock.rs:MoonDockPanel` builder from its `PanelView` method, which
/// would make the dock ignore the caller's panel controls or omit its tab suffix.
#[gpui::test]
fn moon_dock_panel_builder_flags_are_observable(cx: &mut gpui::TestAppContext) {
    let window = cx.add_window(|_, _| DockTestHarness);
    cx.update_window(window.into(), |_, window, cx| {
        let bare = MoonDockPanel::new("orders", "Orders", |_, _| div().into_any_element());
        assert!(PanelView::title_suffix(&bare, window, cx).is_none());

        let panel = MoonDockPanel::new("orders", "Orders", |_, _| div().into_any_element())
            .background_policy(MoonBackgroundPolicy::NoFill)
            .closable(false)
            .zoomable(false)
            .detachable(true)
            .show_dock_header(true)
            .visible(false)
            .tab_suffix(|_, _| div().into_any_element());

        assert_eq!(
            PanelView::background_policy(&panel, cx),
            MoonBackgroundPolicy::NoFill
        );
        assert!(!PanelView::closable(&panel, cx));
        assert!(!PanelView::zoomable(&panel, cx));
        assert!(PanelView::detachable(&panel, cx));
        assert!(PanelView::show_dock_header(&panel, cx));
        assert!(!PanelView::visible(&panel, cx));
        assert!(PanelView::title_suffix(&panel, window, cx).is_some());
    })
    .unwrap();
}

/// Catches applying `dock.rs:TabPanel::active_index` on every standalone re-render, which would
/// jump a user-clicked standalone tab back to the builder's default first item.
#[gpui::test]
fn standalone_tab_panel_keeps_user_selection_across_renders(cx: &mut gpui::TestAppContext) {
    cx.update(crate::init);
    let first_probe = Rc::new(PanelProbe::default());
    let second_probe = Rc::new(PanelProbe::default());
    let (first, second) = cx.update(|cx| {
        (
            tracking_panel("first", first_probe.clone(), cx),
            tracking_panel("second", second_probe.clone(), cx),
        )
    });
    let window = cx.add_window(move |_, _| StandaloneTabHarness { first, second });
    let mut cx = VisualTestContext::from_window(window.into(), cx);
    cx.update(|window, _| window.refresh());
    cx.run_until_parked();

    let second_tab = cx
        .debug_bounds("standalone-tabs:tab-host:1")
        .expect("the second standalone tab must expose rendered bounds");
    assert!(first_probe.active.get());
    assert!(!second_probe.active.get());

    cx.simulate_click(second_tab.center(), Modifiers::default());
    cx.run_until_parked();
    assert!(!first_probe.active.get());
    assert!(second_probe.active.get());
    let calls_after_click = (
        first_probe.active_calls.get(),
        second_probe.active_calls.get(),
    );

    cx.update(|window, _| window.refresh());
    cx.run_until_parked();
    assert!(!first_probe.active.get());
    assert!(second_probe.active.get());
    assert_eq!(
        (
            first_probe.active_calls.get(),
            second_probe.active_calls.get(),
        ),
        calls_after_click,
        "an unrelated render must not reset or reannounce the standalone selection"
    );
}

/// Catches removing `DockEvent::PanelActivated` from `dock.rs:TabPanel`'s tab click, which would
/// leave the host's persisted Auto tab unchanged after the operator selects another surface.
#[gpui::test]
fn dock_tab_click_emits_the_exact_activated_panel_name(cx: &mut gpui::TestAppContext) {
    cx.update(crate::init);
    let activations = Rc::new(RefCell::new(Vec::new()));
    let dock_slot = Rc::new(RefCell::new(None));
    let window = cx.add_window({
        let activations = activations.clone();
        let dock_slot = dock_slot.clone();
        move |window, cx| {
            let dock = cx.new(|cx| DockArea::new("click-dock", None, window, cx));
            dock.update(cx, |dock, cx| {
                dock.set_center(
                    DockItem::Tabs {
                        items: vec![panel("report"), panel("chart")],
                        active_ix: 0,
                    },
                    window,
                    cx,
                );
            });
            cx.subscribe(&dock, move |_, _, event: &DockEvent, _| {
                if let DockEvent::PanelActivated { panel_name } = event {
                    activations.borrow_mut().push(panel_name.to_string());
                }
            })
            .detach();
            *dock_slot.borrow_mut() = Some(dock.clone());
            DockEntityHarness { dock }
        }
    });
    let dock = dock_slot
        .borrow()
        .clone()
        .expect("the test window must construct its dock");
    let mut visual = VisualTestContext::from_window(window.into(), cx);
    visual.update(|window, _| window.refresh());
    visual.run_until_parked();

    let chart_tab = visual
        .debug_bounds("click-dock:center:tab-host:1")
        .expect("the second dock tab must expose rendered bounds");
    visual.simulate_click(chart_tab.center(), Modifiers::default());
    visual.run_until_parked();

    assert_eq!(activations.borrow().as_slice(), ["chart"]);
    visual.update(|_, cx| {
        let DockItem::Tabs { active_ix, .. } = &dock.read(cx).center else {
            panic!("the click test must retain its tab group");
        };
        assert_eq!(*active_ix, 1);
    });
}

/// Catches leaving `dock.rs:DockItem::with_panel_added` as a single panel, which would discard
/// either the existing or newly opened panel instead of exposing both as tabs.
#[test]
fn dock_item_add_panel_creates_tabs_and_activates_new_panel() {
    let first = panel("first");
    let second = panel("second");

    let item = DockItem::Panel(first.clone()).with_panel_added(second.clone());

    let DockItem::Tabs { items, active_ix } = item else {
        panic!("expected adding a panel to a panel to create a tab set");
    };
    assert_eq!(active_ix, 1);
    assert_eq!(items.len(), 2);
    assert!(Rc::ptr_eq(&items[0], &first));
    assert!(Rc::ptr_eq(&items[1], &second));
}

/// Catches removing an edge clamp in `dock.rs:DockArea::clamp_tile_meta`, which would leave
/// detached tiles partly off-screen or too short to interact with.
#[test]
fn dock_clamps_tile_meta_inside_root_bounds() {
    let bounds = Bounds::new(point(px(0.0), px(0.0)), size(px(300.0), px(200.0)));
    let clamped = DockArea::clamp_tile_meta(
        TileMeta {
            x: -50.0,
            y: 500.0,
            w: 900.0,
            h: 20.0,
            z_index: 7,
        },
        bounds,
    );

    assert_eq!(clamped.x, 0.0);
    assert_eq!(clamped.y, 104.0);
    assert_eq!(clamped.w, 300.0);
    assert_eq!(clamped.h, DOCK_TILE_MIN_H);
    assert_eq!(clamped.z_index, 7);
}

/// Catches resolving the target before removal in `dock.rs:DockArea::move_panel_to_tabs`, which
/// would insert a moved tab into a stale path after its source strip collapses.
#[gpui::test]
fn move_panel_to_tabs_resolves_target_after_take(cx: &mut gpui::TestAppContext) {
    cx.update(|cx| {
        let first = panel("first");
        let moved = panel("moved");
        let target_a = panel("target_a");
        let target_b = panel("target_b");
        let mut dock = DockArea::test_with_center(DockItem::Split {
            horizontal: true,
            sizes: Vec::new(),
            items: vec![
                DockItem::Tabs {
                    items: vec![first.clone(), moved.clone()],
                    active_ix: 1,
                },
                DockItem::Tabs {
                    items: vec![target_a.clone(), target_b.clone()],
                    active_ix: 0,
                },
            ],
        });

        assert!(dock.move_panel_to_tabs("moved", DockRoot::Center, &[1], 1, cx));

        let DockItem::Split { items, .. } = &dock.center else {
            panic!("expected root split to survive tab move");
        };
        assert_eq!(items.len(), 2);

        let DockItem::Panel(panel) = &items[0] else {
            panic!("source tab strip should collapse to its remaining panel");
        };
        assert_eq!(panel.panel_name(cx).as_ref(), "first");

        let DockItem::Tabs { items, active_ix } = &items[1] else {
            panic!("target tab strip should stay the target");
        };
        let names = items
            .iter()
            .map(|panel| panel.panel_name(cx).to_string())
            .collect::<Vec<_>>();
        assert_eq!(names, vec!["target_a", "moved", "target_b"]);
        assert_eq!(*active_ix, 1);
    });
}

/// Catches taking the source before the self-drop guard in
/// `dock.rs:DockArea::move_panel_to_tabs`, which would remove a panel when it is dropped onto
/// itself.
#[gpui::test]
fn move_panel_to_tabs_ignores_self_drop_before_take(cx: &mut gpui::TestAppContext) {
    cx.update(|cx| {
        let only = panel("only");
        let mut dock = DockArea::test_with_center(DockItem::Panel(only.clone()));

        assert!(!dock.move_panel_to_tabs("only", DockRoot::Center, &[], 0, cx));

        let DockItem::Panel(panel) = &dock.center else {
            panic!("self-drop must leave the original panel in place");
        };
        assert_eq!(panel.panel_name(cx).as_ref(), "only");
    });
}

/// Return the stable names of a tab or tile strip in order.
fn strip_names(items: &[Rc<dyn PanelView>], cx: &gpui::App) -> Vec<String> {
    items
        .iter()
        .map(|panel| panel.panel_name(cx).to_string())
        .collect()
}

/// Catches resolving the split target before removal in `dock.rs:DockArea::move_panel_to_split`:
/// taking the only panel of the left slot collapses the root split, so the stale path `[1]` no
/// longer exists and the moved panel would be appended to the target tabs instead of split below.
#[gpui::test]
fn move_panel_to_split_resolves_target_after_take(cx: &mut gpui::TestAppContext) {
    cx.update(|cx| {
        let mut dock = DockArea::test_with_center(DockItem::Split {
            horizontal: true,
            sizes: Vec::new(),
            items: vec![
                DockItem::Panel(panel("moved")),
                DockItem::Tabs {
                    items: vec![panel("target_a"), panel("target_b")],
                    active_ix: 0,
                },
            ],
        });

        assert!(dock.move_panel_to_split(
            "moved",
            DockRoot::Center,
            &[1],
            DockSplitPlacement::Bottom,
            cx,
        ));

        let DockItem::Split {
            horizontal, items, ..
        } = &dock.center
        else {
            panic!("a bottom split must wrap the re-resolved target");
        };
        assert!(!*horizontal);
        assert_eq!(items.len(), 2);
        let DockItem::Tabs { items: tabs, .. } = &items[0] else {
            panic!("the target tab strip must stay first");
        };
        assert_eq!(strip_names(tabs, cx), vec!["target_a", "target_b"]);
        let DockItem::Panel(moved) = &items[1] else {
            panic!("the moved panel must become the bottom slot");
        };
        assert_eq!(moved.panel_name(cx).as_ref(), "moved");
    });
}

/// Catches taking the source before the self-drop guard in
/// `dock.rs:DockArea::move_panel_to_split`, which would remove a panel when it is split against
/// itself.
#[gpui::test]
fn move_panel_to_split_ignores_self_drop_before_take(cx: &mut gpui::TestAppContext) {
    cx.update(|cx| {
        let mut dock = DockArea::test_with_center(DockItem::Panel(panel("only")));

        assert!(!dock.move_panel_to_split(
            "only",
            DockRoot::Center,
            &[],
            DockSplitPlacement::Right,
            cx,
        ));

        let DockItem::Panel(panel) = &dock.center else {
            panic!("self-drop must leave the original panel in place");
        };
        assert_eq!(panel.panel_name(cx).as_ref(), "only");
    });
}

/// Catches the refused-insertion fallback of `dock.rs:DockArea::move_panel_to_tabs` collapsing the
/// whole center into the moved panel: a tile target refuses tab insertion, so the panel must join
/// the first remaining tab strip, or, with none left, a new bottom slot beside the old center,
/// and the move still reports failure.
#[gpui::test]
fn move_panel_to_tabs_falls_back_without_replacing_the_center(cx: &mut gpui::TestAppContext) {
    cx.update(|cx| {
        let tiles = || DockItem::Tiles {
            items: vec![panel("tile_a"), panel("tile_b")],
            metas: Vec::new(),
        };

        let mut dock = DockArea::test_with_center(DockItem::Split {
            horizontal: true,
            sizes: Vec::new(),
            items: vec![
                DockItem::Tabs {
                    items: vec![panel("moved"), panel("keep"), panel("other")],
                    active_ix: 0,
                },
                tiles(),
            ],
        });
        assert!(!dock.move_panel_to_tabs("moved", DockRoot::Center, &[1], 0, cx));
        let DockItem::Split { items, .. } = &dock.center else {
            panic!("the root split must survive a refused tab insertion");
        };
        let DockItem::Tabs {
            items: tabs,
            active_ix,
        } = &items[0]
        else {
            panic!("the source strip keeps two panels and stays a tab strip");
        };
        assert_eq!(strip_names(tabs, cx), vec!["keep", "other", "moved"]);
        assert_eq!(*active_ix, 2);
        let DockItem::Tiles {
            items: tile_items, ..
        } = &items[1]
        else {
            panic!("the refusing tile target must stay unchanged");
        };
        assert_eq!(strip_names(tile_items, cx), vec!["tile_a", "tile_b"]);

        let mut dock = DockArea::test_with_center(DockItem::Split {
            horizontal: true,
            sizes: Vec::new(),
            items: vec![
                DockItem::Tabs {
                    items: vec![panel("moved"), panel("keep")],
                    active_ix: 0,
                },
                tiles(),
            ],
        });
        assert!(!dock.move_panel_to_tabs("moved", DockRoot::Center, &[1], 0, cx));
        let DockItem::Split {
            horizontal, items, ..
        } = &dock.center
        else {
            panic!("with no tab strip left the old center must be wrapped, not replaced");
        };
        assert!(!*horizontal);
        assert_eq!(items.len(), 2);
        let DockItem::Split { items: old, .. } = &items[0] else {
            panic!("the old center must stay first");
        };
        let DockItem::Panel(keep) = &old[0] else {
            panic!("the source strip collapses to its remaining panel");
        };
        assert_eq!(keep.panel_name(cx).as_ref(), "keep");
        assert!(matches!(old[1], DockItem::Tiles { .. }));
        let DockItem::Panel(moved) = &items[1] else {
            panic!("the moved panel must become the new bottom slot");
        };
        assert_eq!(moved.panel_name(cx).as_ref(), "moved");
    });
}

/// Catches rebuilding `dock.rs:DockArea::apply_named_layout` through panel factories, which would
/// reset local filters or duplicate lifecycle hooks when restoring Classic.
#[gpui::test]
fn named_layout_reuses_instances_and_drops_auto_only_panels(cx: &mut gpui::TestAppContext) {
    let window = cx.add_window(|_, _| DockTestHarness);
    let layout_events = Rc::new(Cell::new(0));
    let (dock, snapshot, report, orders, auto_only, report_probe, orders_probe, auto_probe) = cx
        .update_window(window.into(), {
            let layout_events = layout_events.clone();
            move |_, window, cx| {
                let report_probe = Rc::new(PanelProbe::default());
                let orders_probe = Rc::new(PanelProbe::default());
                let auto_probe = Rc::new(PanelProbe::default());
                let report = tracking_panel("report", report_probe.clone(), cx);
                let orders = tracking_panel("orders", orders_probe.clone(), cx);
                let auto_only = tracking_panel("auto-only", auto_probe.clone(), cx);
                let dock = cx.new(|cx| DockArea::new("snapshot-dock", None, window, cx));

                dock.update(cx, |dock, cx| {
                    dock.set_center(
                        DockItem::Tabs {
                            items: vec![orders.clone(), report.clone()],
                            active_ix: 0,
                        },
                        window,
                        cx,
                    );
                    dock.toggle_zoom_panel("report", window, cx);
                });
                let snapshot = dock.read(cx).named_layout(cx);
                cx.subscribe(&dock, move |_, event: &DockEvent, _| {
                    if matches!(event, DockEvent::LayoutChanged) {
                        layout_events.set(layout_events.get() + 1);
                    }
                })
                .detach();
                (
                    dock,
                    snapshot,
                    report,
                    orders,
                    auto_only,
                    report_probe,
                    orders_probe,
                    auto_probe,
                )
            }
        })
        .unwrap();
    cx.run_until_parked();
    layout_events.set(0);

    cx.update_window(window.into(), |_, window, cx| {
        dock.update(cx, |dock, cx| {
            let topology = DockTopologyByName::tab_preset(["report", "orders"]);
            assert!(dock.apply_topology_by_name(&topology, vec![auto_only.clone()], window, cx,));
        });
    })
    .unwrap();
    cx.run_until_parked();
    assert_eq!(layout_events.get(), 1);
    assert!(report_probe.zoomed.get());
    assert_eq!(auto_probe.added_calls.get(), 1);

    cx.update_window(window.into(), |_, window, cx| {
        dock.update(cx, |dock, cx| {
            assert!(dock.apply_named_layout(&snapshot, Vec::new(), window, cx));
        });
    })
    .unwrap();
    cx.run_until_parked();
    assert_eq!(layout_events.get(), 2);

    cx.update_window(window.into(), |_, _window, cx| {
        let restored_report = dock.read(cx).find_panel_named("report", cx).unwrap();
        let restored_orders = dock.read(cx).find_panel_named("orders", cx).unwrap();
        assert!(Rc::ptr_eq(&restored_report, &report));
        assert!(Rc::ptr_eq(&restored_orders, &orders));
        assert_eq!(report_probe.added_calls.get(), 1);
        assert_eq!(orders_probe.added_calls.get(), 1);
        assert_eq!(report_probe.removed_calls.get(), 0);
        assert_eq!(orders_probe.removed_calls.get(), 0);
        assert_eq!(auto_probe.removed_calls.get(), 1);
        assert!(dock.read(cx).find_panel_named("auto-only", cx).is_none());
        assert_eq!(dock.read(cx).zoomed_panel.as_deref(), Some("report"));
        assert!(report_probe.zoomed.get());
        assert_eq!(report_probe.zoom_calls.get(), 1);
        assert!(!orders_probe.zoomed.get());
        assert_eq!(orders_probe.zoom_calls.get(), 0);
    })
    .unwrap();
}

/// Catches changing `dock.rs:DockArea::take_panel_by_name` to stop at one root, return a rebuilt
/// panel, or repeat lifecycle callbacks for duplicate occurrences; any of those edits would leak
/// a Classic-only panel into Auto or discard its retained local state.
#[gpui::test]
fn take_panel_removes_all_roots_and_restores_the_canonical_rc_once(cx: &mut gpui::TestAppContext) {
    let window = cx.add_window(|_, _| DockTestHarness);
    let layout_events = Rc::new(Cell::new(0));
    let (dock, snapshot, canonical, canonical_probe, duplicate_probe, bottom_probe) = cx
        .update_window(window.into(), {
            let layout_events = layout_events.clone();
            move |_, window, cx| {
                let canonical_probe = Rc::new(PanelProbe::default());
                let duplicate_probe = Rc::new(PanelProbe::default());
                let bottom_probe = Rc::new(PanelProbe::default());
                let canonical = tracking_panel("news", canonical_probe.clone(), cx);
                let duplicate = tracking_panel("news", duplicate_probe.clone(), cx);
                let bottom_duplicate = tracking_panel("news", bottom_probe.clone(), cx);
                canonical.set_active(true, window, cx);
                duplicate.set_active(true, window, cx);
                bottom_duplicate.set_active(true, window, cx);
                canonical.set_zoomed(true, window, cx);

                let dock = cx.new(|_| {
                    let mut dock = DockArea::test_with_center(DockItem::Tabs {
                        items: vec![canonical.clone(), canonical.clone(), panel("center-other")],
                        active_ix: 0,
                    });
                    dock.left = Some((DockItem::Panel(duplicate.clone()), 160.0, true));
                    dock.right = Some((
                        DockItem::Tabs {
                            items: vec![duplicate, panel("right-other")],
                            active_ix: 0,
                        },
                        170.0,
                        true,
                    ));
                    dock.bottom = Some((DockItem::Panel(bottom_duplicate), 180.0, true));
                    dock.zoomed_panel = Some("news".into());
                    dock
                });
                let snapshot = dock.read(cx).named_layout(cx);
                cx.subscribe(&dock, move |_, event: &DockEvent, _| {
                    if matches!(event, DockEvent::LayoutChanged) {
                        layout_events.set(layout_events.get() + 1);
                    }
                })
                .detach();
                (
                    dock,
                    snapshot,
                    canonical,
                    canonical_probe,
                    duplicate_probe,
                    bottom_probe,
                )
            }
        })
        .unwrap();

    let taken = cx
        .update_window(window.into(), |_, window, cx| {
            dock.update(cx, |dock, cx| {
                dock.take_panel_by_name("news", window, cx)
                    .expect("the canonical News identity must be returned")
            })
        })
        .unwrap();
    cx.run_until_parked();

    assert!(Rc::ptr_eq(&taken, &canonical));
    assert_eq!(layout_events.get(), 1);
    for probe in [&canonical_probe, &duplicate_probe, &bottom_probe] {
        assert!(!probe.active.get());
        assert_eq!(probe.active_calls.get(), 2);
        assert_eq!(probe.removed_calls.get(), 1);
    }
    assert!(!canonical_probe.zoomed.get());
    assert_eq!(canonical_probe.zoom_calls.get(), 2);
    assert!(!canonical_probe.removed_while_zoomed.get());
    cx.update(|cx| {
        assert!(dock.read(cx).find_panel_named("news", cx).is_none());
        assert!(
            !dock
                .read(cx)
                .topology_by_name(cx)
                .panel_names()
                .iter()
                .any(|name| name == "news")
        );
    });

    cx.update_window(window.into(), |_, window, cx| {
        dock.update(cx, |dock, cx| {
            assert!(dock.apply_named_layout(&snapshot, vec![taken.clone()], window, cx));
        });
    })
    .unwrap();
    cx.run_until_parked();
    cx.update(|cx| {
        let restored = dock
            .read(cx)
            .find_panel_named("news", cx)
            .expect("the saved layout must restore News");
        assert!(Rc::ptr_eq(&restored, &canonical));
        assert_eq!(canonical_probe.added_calls.get(), 1);
        assert_eq!(canonical_probe.removed_calls.get(), 1);
        assert_eq!(duplicate_probe.added_calls.get(), 0);
        assert_eq!(bottom_probe.added_calls.get(), 0);
    });
}

/// Catches deduplicating lifecycle callbacks or stopping at one root in
/// `dock.rs:DockArea::remove_panel_by_name`, which would leave matching dock occurrences or their
/// existing per-occurrence host cleanup behind after a destructive removal.
#[gpui::test]
fn remove_panel_clears_all_roots_and_preserves_occurrence_lifecycle(cx: &mut gpui::TestAppContext) {
    let window = cx.add_window(|_, _| DockTestHarness);
    let layout_events = Rc::new(Cell::new(0));
    let (dock, canonical_probe, duplicate_probe, bottom_probe) = cx
        .update_window(window.into(), {
            let layout_events = layout_events.clone();
            move |_, window, cx| {
                let canonical_probe = Rc::new(PanelProbe::default());
                let duplicate_probe = Rc::new(PanelProbe::default());
                let bottom_probe = Rc::new(PanelProbe::default());
                let canonical = tracking_panel("news", canonical_probe.clone(), cx);
                let duplicate = tracking_panel("news", duplicate_probe.clone(), cx);
                let bottom_duplicate = tracking_panel("news", bottom_probe.clone(), cx);
                canonical.set_active(true, window, cx);
                duplicate.set_active(true, window, cx);
                bottom_duplicate.set_active(true, window, cx);
                canonical.set_zoomed(true, window, cx);

                let dock = cx.new(|_| {
                    let mut dock = DockArea::test_with_center(DockItem::Tabs {
                        items: vec![canonical.clone(), canonical, panel("center-other")],
                        active_ix: 0,
                    });
                    dock.left = Some((DockItem::Panel(duplicate.clone()), 160.0, true));
                    dock.right = Some((
                        DockItem::Tabs {
                            items: vec![duplicate, panel("right-other")],
                            active_ix: 0,
                        },
                        170.0,
                        true,
                    ));
                    dock.bottom = Some((DockItem::Panel(bottom_duplicate), 180.0, true));
                    dock.zoomed_panel = Some("news".into());
                    dock
                });
                cx.subscribe(&dock, move |_, event: &DockEvent, _| {
                    if matches!(event, DockEvent::LayoutChanged) {
                        layout_events.set(layout_events.get() + 1);
                    }
                })
                .detach();
                (dock, canonical_probe, duplicate_probe, bottom_probe)
            }
        })
        .unwrap();

    cx.update_window(window.into(), |_, window, cx| {
        dock.update(cx, |dock, cx| {
            assert!(dock.remove_panel_by_name("news", window, cx));
        });
    })
    .unwrap();
    cx.run_until_parked();

    assert_eq!(layout_events.get(), 1);
    assert_eq!(canonical_probe.removed_calls.get(), 2);
    assert_eq!(duplicate_probe.removed_calls.get(), 2);
    assert_eq!(bottom_probe.removed_calls.get(), 1);
    for probe in [&canonical_probe, &duplicate_probe, &bottom_probe] {
        assert!(probe.active.get());
        assert_eq!(probe.active_calls.get(), 1);
    }
    assert!(canonical_probe.zoomed.get());
    assert_eq!(canonical_probe.zoom_calls.get(), 1);
    assert!(canonical_probe.removed_while_zoomed.get());
    cx.update(|cx| {
        assert!(dock.read(cx).zoomed_panel.is_none());
        assert!(dock.read(cx).find_panel_named("news", cx).is_none());
        assert!(
            !dock
                .read(cx)
                .topology_by_name(cx)
                .panel_names()
                .iter()
                .any(|name| name == "news")
        );
    });
}

/// Catches moving `dock.rs:install_resolved_layout`'s zoom reset below `Panel::on_removed`, which
/// would let a panel tear down while it still believes it owns the full-dock zoom surface.
#[gpui::test]
fn layout_replacement_clears_zoom_before_removing_the_panel(cx: &mut gpui::TestAppContext) {
    let window = cx.add_window(|_, _| DockTestHarness);
    cx.update_window(window.into(), |_, window, cx| {
        let chart_probe = Rc::new(PanelProbe::default());
        let chart = tracking_panel("chart", chart_probe.clone(), cx);
        let report = panel("report");
        let dock = cx.new(|cx| DockArea::new("zoom-removal-dock", None, window, cx));
        dock.update(cx, |dock, cx| {
            dock.set_center(DockItem::Panel(chart), window, cx);
            dock.toggle_zoom_panel("chart", window, cx);
            assert!(chart_probe.zoomed.get());

            let layout = DockNamedLayout {
                topology: DockTopologyByName::tab_preset(["report"]),
                active_tabs: HashMap::new(),
                zoomed_panel: None,
            };
            assert!(dock.apply_named_layout(&layout, vec![report], window, cx));
        });

        assert_eq!(chart_probe.removed_calls.get(), 1);
        assert!(
            !chart_probe.removed_while_zoomed.get(),
            "the outgoing zoom edge must close before the destructive removal callback"
        );
    })
    .unwrap();
}

/// Closing a side root must stop its selected panel without waiting for another hidden render.
#[gpui::test]
fn side_root_open_state_drives_activity_and_preserves_zoom(cx: &mut gpui::TestAppContext) {
    let window = cx.add_window(|_, _| DockTestHarness);
    cx.update_window(window.into(), |_, window, cx| {
        let assets = Rc::new(PanelProbe::default());
        let log = Rc::new(PanelProbe::default());
        let chart = Rc::new(PanelProbe::default());
        let items = vec![
            tracking_panel("assets", assets.clone(), cx),
            tracking_panel("log", log.clone(), cx),
        ];
        let runtime = cx.new(|_| MoonTabPanelRuntimeState::default());
        let center = tracking_panel("chart", chart.clone(), cx);
        let dock = cx.new(|_| DockArea::test_with_center(DockItem::Panel(center)));
        dock.update(cx, |dock, cx| {
            dock.right = Some((
                DockItem::Tabs {
                    items,
                    active_ix: 1,
                },
                240.,
                true,
            ));
            dock.tab_runtime_states
                .insert("test-dock:right".into(), runtime.downgrade());
            dock.sync_layout_active(window, cx);
            assert!(!assets.active.get());
            assert!(log.active.get());

            assert!(dock.set_dock_open(super::DockPlacement::Right, false, window, cx));
            assert!(
                !log.active.get(),
                "a closed side root cannot keep its panel active"
            );
            assert_eq!(runtime.read(cx).notified_active, Some((None, 2)));
            let calls = log.active_calls.get();
            assert!(!dock.set_dock_open(super::DockPlacement::Right, false, window, cx));
            assert_eq!(
                log.active_calls.get(),
                calls,
                "unchanged state has no lifecycle edge"
            );

            assert!(dock.toggle_dock(super::DockPlacement::Right, window, cx));
            assert!(log.active.get());
            assert!(!assets.active.get());
            assert_eq!(runtime.read(cx).active_ix, 1);

            dock.toggle_zoom_panel("chart", window, cx);
            assert!(!log.active.get());
            let chart_calls = chart.active_calls.get();
            assert!(dock.set_dock_open(super::DockPlacement::Right, false, window, cx));
            assert!(dock.toggle_dock(super::DockPlacement::Right, window, cx));
            assert_eq!(
                chart.active_calls.get(),
                chart_calls,
                "unchanged zoom has no activity edges"
            );
            assert!(
                !log.active.get(),
                "reopening must not activate behind another panel's zoom"
            );
            dock.clear_zoom(window, cx);
            assert!(log.active.get());
            assert!(!assets.active.get());
        });
    })
    .unwrap();
}

/// Catches making `dock.rs:DockArea::sync_layout_active` ignore `zoomed_panel`, which would keep
/// the hidden normal tab active while the visible zoom surface reports no active panel.
#[gpui::test]
fn zoomed_layout_replacement_activates_only_the_visible_zoom_surface(
    cx: &mut gpui::TestAppContext,
) {
    let window = cx.add_window(|_, _| DockTestHarness);
    cx.update_window(window.into(), |_, window, cx| {
        let orders_probe = Rc::new(PanelProbe::default());
        let chart_probe = Rc::new(PanelProbe::default());
        let orders = tracking_panel("orders", orders_probe.clone(), cx);
        let chart = tracking_panel("chart", chart_probe.clone(), cx);
        let center_state = cx.new(|_| MoonTabPanelRuntimeState {
            active_ix: 1,
            notified_active: Some((Some(SharedString::from("stale")), 9)),
        });
        let zoom_state = cx.new(|_| MoonTabPanelRuntimeState {
            active_ix: 0,
            notified_active: Some((None, 0)),
        });
        let dock = cx.new(|_| {
            DockArea::test_with_center(DockItem::Tabs {
                items: vec![orders.clone(), chart.clone()],
                active_ix: 0,
            })
        });
        orders.set_active(true, window, cx);
        chart.set_active(true, window, cx);

        dock.update(cx, |dock, cx| {
            dock.tab_runtime_states
                .insert("test-dock:center".to_string(), center_state.downgrade());
            dock.tab_runtime_states
                .insert("test-dock:zoom".to_string(), zoom_state.downgrade());
            dock.toggle_zoom_panel("chart", window, cx);
            let layout = dock.named_layout(cx);
            dock.clear_zoom(window, cx);
            assert!(dock.apply_named_layout(&layout, Vec::new(), window, cx));
        });

        assert!(!orders_probe.active.get());
        assert!(chart_probe.active.get());
        assert!(chart_probe.zoomed.get());
        assert_eq!(center_state.read(cx).active_ix, 0);
        assert_eq!(
            center_state.read(cx).notified_active,
            Some((None, 2)),
            "the hidden normal tab runtime must retain its index but announce no visible panel"
        );
        assert_eq!(zoom_state.read(cx).active_ix, 0);
        assert_eq!(
            zoom_state.read(cx).notified_active,
            Some((Some(SharedString::from("chart")), 1))
        );
    })
    .unwrap();
}

/// Catches leaving `dock.rs:DockArea::activate_panel_by_name` underneath another panel's zoom,
/// which would update a hidden tab while the operator still sees the old full-dock surface.
#[gpui::test]
fn named_activation_clears_foreign_zoom_with_one_layout_event(cx: &mut gpui::TestAppContext) {
    let window = cx.add_window(|_, _| DockTestHarness);
    let layout_events = Rc::new(Cell::new(0));
    let (dock, report_probe, chart_probe, center_state, zoom_state) = cx
        .update_window(window.into(), {
            let layout_events = layout_events.clone();
            move |_, window, cx| {
                let report_probe = Rc::new(PanelProbe::default());
                let chart_probe = Rc::new(PanelProbe::default());
                let report = tracking_panel("report", report_probe.clone(), cx);
                let chart = tracking_panel("chart", chart_probe.clone(), cx);
                let center_state = cx.new(|_| MoonTabPanelRuntimeState::default());
                let zoom_state = cx.new(|_| MoonTabPanelRuntimeState::default());
                let dock = cx.new(|_| {
                    DockArea::test_with_center(DockItem::Tabs {
                        items: vec![report, chart],
                        active_ix: 0,
                    })
                });
                dock.update(cx, |dock, cx| {
                    dock.tab_runtime_states
                        .insert("test-dock:center".to_string(), center_state.downgrade());
                    dock.tab_runtime_states
                        .insert("test-dock:zoom".to_string(), zoom_state.downgrade());
                    dock.toggle_zoom_panel("report", window, cx);
                });
                cx.subscribe(&dock, move |_, event: &DockEvent, _| {
                    if matches!(event, DockEvent::LayoutChanged) {
                        layout_events.set(layout_events.get() + 1);
                    }
                })
                .detach();
                (dock, report_probe, chart_probe, center_state, zoom_state)
            }
        })
        .unwrap();
    cx.run_until_parked();
    layout_events.set(0);

    cx.update_window(window.into(), |_, window, cx| {
        dock.update(cx, |dock, cx| {
            assert!(dock.activate_panel_by_name("chart", window, cx));
        });
    })
    .unwrap();
    cx.run_until_parked();

    assert_eq!(layout_events.get(), 1);
    cx.update(|cx| {
        assert!(dock.read(cx).zoomed_panel.is_none());
        assert!(!report_probe.zoomed.get());
        assert!(!report_probe.active.get());
        assert!(chart_probe.active.get());
        assert_eq!(center_state.read(cx).active_ix, 1);
        assert_eq!(
            center_state.read(cx).notified_active,
            Some((Some(SharedString::from("chart")), 2))
        );
        assert_eq!(zoom_state.read(cx).notified_active, Some((None, 1)));
    });
}

/// Catches adding active, zoom, or panel payload fields to `dock.rs:DockTopologyByName`, which
/// would leak one group's runtime state into every Auto workspace window after persistence.
#[test]
fn topology_serialization_is_normalized_and_runtime_state_free() {
    let noisy = DockTopologyByName {
        center: DockTopologyNode::Tabs {
            names: vec!["chart".into(), "chart".into(), "report".into()],
        },
        left: Some(DockTopologySide {
            item: DockTopologyNode::Empty,
            size: f32::NAN,
            open: true,
        }),
        right: None,
        bottom: None,
    };
    let expected = DockTopologyByName::tab_preset(["chart", "report"]);

    assert_eq!(noisy, expected);
    assert_eq!(noisy.panel_names(), vec!["chart", "report"]);
    let json = serde_json::to_string(&noisy.normalized()).unwrap();
    assert!(!json.contains("active"));
    assert!(!json.contains("zoom"));
    assert!(!json.contains("payload"));
    assert!(!json.contains("group"));
}

/// Catches dropping unknown, omitted, or duplicate live identities in
/// `dock.rs:DockArea::apply_topology_by_name`, which would make future or detached panels vanish
/// when applying the shared Auto workspace.
#[gpui::test]
fn named_tab_preset_orders_known_panels_and_appends_unknown_once(cx: &mut gpui::TestAppContext) {
    let window = cx.add_window(|_, _| DockTestHarness);
    cx.update_window(window.into(), |_, window, cx| {
        let chart = panel("chart");
        let future = panel("future");
        let report = panel("report");
        let detached = panel("detached");
        let dock = cx.new(|_| {
            DockArea::test_with_center(DockItem::Split {
                horizontal: false,
                items: vec![
                    DockItem::Panel(chart.clone()),
                    DockItem::Tabs {
                        items: vec![future.clone(), report.clone(), chart.clone()],
                        active_ix: 0,
                    },
                ],
                sizes: vec![None, Some(180.0)],
            })
        });

        dock.update(cx, |dock, cx| {
            let topology = DockTopologyByName {
                center: DockTopologyNode::Tabs {
                    names: vec![
                        "report".into(),
                        "missing".into(),
                        "report".into(),
                        "chart".into(),
                    ],
                },
                left: None,
                right: None,
                bottom: None,
            };
            assert!(dock.apply_topology_by_name(&topology, vec![detached.clone()], window, cx,));
        });

        let DockItem::Tabs { items, active_ix } = &dock.read(cx).center else {
            panic!("repaired panels should become one tab group");
        };
        let names = items
            .iter()
            .map(|panel| panel.panel_name(cx).to_string())
            .collect::<Vec<_>>();
        assert_eq!(names, vec!["report", "chart", "future", "detached"]);
        assert_eq!(
            *active_ix, 2,
            "the previously active future panel must remain active"
        );
        assert_eq!(items.len(), 4);
        assert_eq!(
            items
                .iter()
                .filter(|panel| Rc::ptr_eq(panel, &chart))
                .count(),
            1
        );
        assert!(Rc::ptr_eq(&items[0], &report));
        assert!(Rc::ptr_eq(&items[1], &chart));
        assert!(Rc::ptr_eq(&items[2], &future));
        assert!(Rc::ptr_eq(&items[3], &detached));
    })
    .unwrap();
}

/// Replacing stable-name deduplication in `dock.rs:NamedPanelResolver::new` with `Rc::ptr_eq`
/// must fail: two separately created instances of one logical panel would survive topology repair
/// and keep hidden work alive under duplicate tabs.
#[gpui::test]
fn topology_repair_removes_a_second_identity_with_the_same_stable_name(
    cx: &mut gpui::TestAppContext,
) {
    let window = cx.add_window(|_, _| DockTestHarness);
    let first_probe = Rc::new(PanelProbe::default());
    let duplicate_probe = Rc::new(PanelProbe::default());
    cx.update_window(window.into(), |_, window, cx| {
        let first = tracking_panel("report", first_probe.clone(), cx);
        let duplicate = tracking_panel("report", duplicate_probe.clone(), cx);
        let dock = cx.new(|_| {
            DockArea::test_with_center(DockItem::Tabs {
                items: vec![first.clone(), duplicate],
                active_ix: 0,
            })
        });

        dock.update(cx, |dock, cx| {
            assert!(dock.apply_topology_by_name(
                &DockTopologyByName::tab_preset(["report"]),
                Vec::new(),
                window,
                cx,
            ));
        });

        let DockItem::Panel(remaining) = &dock.read(cx).center else {
            panic!("one stable report identity must remain after repair");
        };
        assert!(Rc::ptr_eq(remaining, &first));
        assert_eq!(duplicate_probe.removed_calls.get(), 1);
        assert_eq!(first_probe.removed_calls.get(), 0);
    })
    .unwrap();
}

/// Catches removing the normalized equality guard in `dock.rs:apply_topology_by_name`, which would
/// rebroadcast a remote Auto revision forever even though the visible topology is already equal.
#[gpui::test]
fn equal_topology_does_not_mutate_or_emit_layout_event(cx: &mut gpui::TestAppContext) {
    let window = cx.add_window(|_, _| DockTestHarness);
    let layout_events = Rc::new(Cell::new(0));
    let (dock, topology) = cx
        .update_window(window.into(), {
            let layout_events = layout_events.clone();
            move |_, _window, cx| {
                let dock = cx.new(|_| {
                    DockArea::test_with_center(DockItem::Tabs {
                        items: vec![panel("chart"), panel("report")],
                        active_ix: 1,
                    })
                });
                let topology = dock.read(cx).topology_by_name(cx);
                cx.subscribe(&dock, move |_, event: &DockEvent, _| {
                    if matches!(event, DockEvent::LayoutChanged) {
                        layout_events.set(layout_events.get() + 1);
                    }
                })
                .detach();
                (dock, topology)
            }
        })
        .unwrap();

    cx.update_window(window.into(), |_, window, cx| {
        dock.update(cx, |dock, cx| {
            assert!(!dock.apply_topology_by_name(&topology, Vec::new(), window, cx));
        });
    })
    .unwrap();
    cx.run_until_parked();
    assert_eq!(layout_events.get(), 0);
}

/// Catches removing tree, keyed runtime, side-dock, or `Panel::set_active` synchronization from
/// `dock.rs:DockArea::activate_panel_by_name`, which would leave an opened chart tab hidden or
/// stale after a trade navigation request.
#[gpui::test]
fn activating_named_panel_updates_tree_runtime_and_panel_state(cx: &mut gpui::TestAppContext) {
    let window = cx.add_window(|_, _| DockTestHarness);
    cx.update_window(window.into(), |_, window, cx| {
        let report_probe = Rc::new(PanelProbe::default());
        let chart_probe = Rc::new(PanelProbe::default());
        let sibling_probe = Rc::new(PanelProbe::default());
        let report = tracking_panel("report", report_probe.clone(), cx);
        let chart = tracking_panel("chart", chart_probe.clone(), cx);
        let sibling = tracking_panel("sibling", sibling_probe.clone(), cx);
        let dock = cx.new(|_| {
            let mut dock = DockArea::test_with_center(DockItem::Empty);
            dock.bottom = Some((
                DockItem::Split {
                    horizontal: true,
                    items: vec![
                        DockItem::Tabs {
                            items: vec![report, chart],
                            active_ix: 0,
                        },
                        DockItem::Panel(sibling),
                    ],
                    sizes: vec![None, Some(180.0)],
                },
                180.0,
                false,
            ));
            dock
        });
        let state = cx.new(|_| MoonTabPanelRuntimeState::default());
        dock.update(cx, |dock, _| {
            dock.tab_runtime_states
                .insert("test-dock:bottom:split:0".to_string(), state.downgrade());
        });

        dock.update(cx, |dock, cx| {
            assert!(dock.activate_panel_by_name("chart", window, cx));
        });

        {
            let dock_ref = dock.read(cx);
            let Some((DockItem::Split { items, .. }, _, open)) = &dock_ref.bottom else {
                panic!("expected the bottom split to survive activation");
            };
            assert!(*open);
            let DockItem::Tabs { active_ix, .. } = &items[0] else {
                panic!("expected the target tab group inside the bottom split");
            };
            assert_eq!(*active_ix, 1);
        }

        assert_eq!(state.read(cx).active_ix, 1);
        assert_eq!(
            state.read(cx).notified_active,
            Some((Some(SharedString::from("chart")), 2))
        );
        assert!(!report_probe.active.get());
        assert!(chart_probe.active.get());
        assert_eq!(report_probe.active_calls.get(), 1);
        assert_eq!(chart_probe.active_calls.get(), 1);
        assert!(sibling_probe.active.get());
        assert_eq!(sibling_probe.active_calls.get(), 1);
    })
    .unwrap();
}

/// Catches omitting or reordering `DockEvent::PanelActivated` in named activation or user move
/// wrappers, which would persist the wrong Auto tab before the accompanying layout update after a
/// programmatic reveal, reorder, cross-group drop, or split transfer.
#[gpui::test]
fn activation_paths_emit_the_exact_stable_panel_name(cx: &mut gpui::TestAppContext) {
    let window = cx.add_window(|_, _| DockTestHarness);
    let event_order = Rc::new(RefCell::new(Vec::new()));
    let dock = cx
        .update_window(window.into(), {
            let event_order = event_order.clone();
            move |_, _window, cx| {
                let dock = cx.new(|_| {
                    DockArea::test_with_center(DockItem::Split {
                        horizontal: true,
                        items: vec![
                            DockItem::Tabs {
                                items: vec![
                                    panel("programmatic"),
                                    panel("reordered"),
                                    panel("transferred"),
                                    panel("split"),
                                ],
                                active_ix: 0,
                            },
                            DockItem::Tabs {
                                items: vec![panel("target-a"), panel("target-b")],
                                active_ix: 0,
                            },
                        ],
                        sizes: Vec::new(),
                    })
                });
                cx.subscribe(&dock, move |_, event: &DockEvent, _| match event {
                    DockEvent::PanelActivated { panel_name } => {
                        event_order
                            .borrow_mut()
                            .push(format!("activated:{panel_name}"));
                    }
                    DockEvent::LayoutChanged => event_order.borrow_mut().push("layout".to_string()),
                    DockEvent::DetachRequested { .. }
                    | DockEvent::PanelCloseRequested { .. }
                    | DockEvent::TabContextMenu { .. }
                    | DockEvent::AddTabRequested { .. } => {}
                })
                .detach();
                dock
            }
        })
        .unwrap();

    cx.update_window(window.into(), |_, window, cx| {
        dock.update(cx, |dock, cx| {
            assert!(dock.activate_panel_by_name("reordered", window, cx));
            assert!(dock.move_tab_before_from_user(DockRoot::Center, &[0], "programmatic", 2, cx,));
            assert!(dock.move_panel_to_tabs_from_user(
                "transferred",
                DockRoot::Center,
                &[1],
                1,
                cx,
            ));
            assert!(dock.move_panel_to_split_from_user(
                "split",
                DockRoot::Center,
                &[1],
                DockSplitPlacement::Right,
                cx,
            ));
        });
    })
    .unwrap();
    cx.run_until_parked();

    assert_eq!(
        event_order.borrow().as_slice(),
        [
            "activated:reordered",
            "layout",
            "activated:programmatic",
            "layout",
            "activated:transferred",
            "layout",
            "activated:split",
            "layout",
        ]
    );
}

/// Catches coupling `dock.rs:DockArea::set_detach_allowed` back to structural editing, which would
/// either allow Auto panels to escape into windows or disable reorder and close at the same time.
#[gpui::test]
fn disabled_detach_keeps_tab_reorder_close_and_activation_enabled(cx: &mut gpui::TestAppContext) {
    let window = cx.add_window(|_, _| DockTestHarness);
    let detach_events = Rc::new(Cell::new(0));
    let close_events = Rc::new(Cell::new(0));
    let dock = cx
        .update_window(window.into(), {
            let detach_events = detach_events.clone();
            let close_events = close_events.clone();
            move |_, _window, cx| {
                let report = panel("report");
                let chart = panel("chart");
                let dock = cx.new(|_| {
                    DockArea::test_with_center(DockItem::Tabs {
                        items: vec![report, chart],
                        active_ix: 0,
                    })
                });
                cx.subscribe(&dock, move |_, event: &DockEvent, _| match event {
                    DockEvent::DetachRequested { .. } => detach_events.set(detach_events.get() + 1),
                    DockEvent::PanelCloseRequested { .. } => {
                        close_events.set(close_events.get() + 1)
                    }
                    DockEvent::LayoutChanged
                    | DockEvent::PanelActivated { .. }
                    | DockEvent::TabContextMenu { .. }
                    | DockEvent::AddTabRequested { .. } => {}
                })
                .detach();
                dock
            }
        })
        .unwrap();
    cx.run_until_parked();

    cx.update_window(window.into(), |_, window, cx| {
        dock.update(cx, |dock, cx| {
            dock.set_detach_allowed(false, cx);
            assert!(dock.move_tab_before_from_user(DockRoot::Center, &[], "chart", 0, cx,));
            dock.request_detach_from_user("report".into(), cx);
            dock.request_close_from_user("report".into(), cx);
            assert!(dock.activate_panel_by_name("chart", window, cx));
        });

        let DockItem::Tabs { items, active_ix } = &dock.read(cx).center else {
            panic!("detach policy must not remove the editable tab strip");
        };
        let names = items
            .iter()
            .map(|panel| panel.panel_name(cx).to_string())
            .collect::<Vec<_>>();
        assert_eq!(names, vec!["chart", "report"]);
        assert_eq!(*active_ix, 0);
    })
    .unwrap();
    cx.run_until_parked();
    assert_eq!(detach_events.get(), 0);
    assert_eq!(close_events.get(), 1);
}

/// Catches coupling `dock.rs:DockArea::set_close_allowed` to structural editing or omitting its
/// request guard, which would either lock Auto's modular dock or expose a close action it refuses.
#[gpui::test]
fn disabled_close_keeps_reorder_split_and_activation_without_emitting_close(
    cx: &mut gpui::TestAppContext,
) {
    let window = cx.add_window(|_, _| DockTestHarness);
    let close_events = Rc::new(Cell::new(0));
    let dock = cx
        .update_window(window.into(), {
            let close_events = close_events.clone();
            move |_, _window, cx| {
                let report = panel("report");
                let chart = panel("chart");
                let dock = cx.new(|_| {
                    DockArea::test_with_center(DockItem::Tabs {
                        items: vec![report, chart],
                        active_ix: 0,
                    })
                });
                cx.subscribe(&dock, move |_, event: &DockEvent, _| {
                    if matches!(event, DockEvent::PanelCloseRequested { .. }) {
                        close_events.set(close_events.get() + 1);
                    }
                })
                .detach();
                dock
            }
        })
        .unwrap();
    cx.run_until_parked();

    cx.update_window(window.into(), |_, window, cx| {
        dock.update(cx, |dock, cx| {
            dock.set_close_allowed(false, cx);
            assert!(dock.move_tab_before_from_user(DockRoot::Center, &[], "chart", 0, cx));
            dock.request_close_from_user("report".into(), cx);
            assert!(dock.activate_panel_by_name("chart", window, cx));
        });
    })
    .unwrap();
    cx.run_until_parked();
    assert_eq!(close_events.get(), 0);

    dock.update(cx, |dock, cx| {
        dock.set_close_allowed(true, cx);
        dock.request_close_from_user("report".into(), cx);
    });
    cx.run_until_parked();
    assert_eq!(close_events.get(), 1);
}

/// Catches removing the pinned guard or insertion clamp from `dock.rs:DockArea` tab moves, which
/// would let a pinned panel drift away from the leading edge.
#[gpui::test]
fn pinned_leading_panel_stays_first_and_blocks_user_drag(cx: &mut gpui::TestAppContext) {
    let window = cx.add_window(|_, _| DockTestHarness);
    cx.update_window(window.into(), |_, _window, cx| {
        let dock = cx.new(|_| {
            DockArea::test_with_center(DockItem::Tabs {
                items: vec![panel("report"), panel("chart"), panel("orders")],
                active_ix: 0,
            })
        });
        dock.update(cx, |dock, cx| {
            assert!(dock.set_pinned_leading_panels(vec!["chart".into()], cx));
            assert!(!dock.move_tab_before_from_user(DockRoot::Center, &[], "chart", 2, cx,));
            assert!(dock.move_tab_before_from_user(DockRoot::Center, &[], "orders", 0, cx,));
        });

        let DockItem::Tabs { items, active_ix } = &dock.read(cx).center else {
            panic!("pinned role must preserve the tab group");
        };
        let names = items
            .iter()
            .map(|panel| panel.panel_name(cx).to_string())
            .collect::<Vec<_>>();
        assert_eq!(names, vec!["chart", "orders", "report"]);
        assert_eq!(
            *active_ix, 1,
            "the successfully dragged orders tab must become active"
        );
    })
    .unwrap();
}

/// Catches removing `DockArea::move_panel_to_split_from_user`'s pinned-target guard, which would
/// let an operational panel split to the left of Charts and break the strict leading workspace
/// route while the persisted topology still appears valid.
#[gpui::test]
fn pinned_subtree_rejects_leading_split_but_accepts_trailing_split(cx: &mut gpui::TestAppContext) {
    let window = cx.add_window(|_, _| DockTestHarness);
    cx.update_window(window.into(), |_, _window, cx| {
        let chart = panel("chart");
        let report = panel("report");
        let dock = cx.new(|_| {
            let mut dock = DockArea::test_with_center(DockItem::Tabs {
                items: vec![chart, report],
                active_ix: 0,
            });
            dock.pinned_leading_panels = vec!["chart".into()];
            dock
        });
        dock.update(cx, |dock, cx| {
            assert!(!dock.move_panel_to_split_from_user(
                "report",
                DockRoot::Center,
                &[],
                DockSplitPlacement::Left,
                cx,
            ));
            let DockItem::Tabs { items, .. } = &dock.center else {
                panic!("rejected leading split must preserve the original tab group");
            };
            assert_eq!(
                items
                    .iter()
                    .map(|panel| panel.panel_name(cx).to_string())
                    .collect::<Vec<_>>(),
                vec!["chart", "report"]
            );

            assert!(dock.move_panel_to_split_from_user(
                "report",
                DockRoot::Center,
                &[],
                DockSplitPlacement::Right,
                cx,
            ));
            let DockItem::Split {
                horizontal, items, ..
            } = &dock.center
            else {
                panic!("trailing split must remain available");
            };
            assert!(*horizontal);
            assert!(items[0].find_panel_named("chart", cx).is_some());
            assert!(items[1].find_panel_named("report", cx).is_some());
        });
    })
    .unwrap();
}

/// Catches limiting `dock.rs:DockItem::enforce_pinned_leading` to tab sorting; an older persisted
/// topology could then restore an operational split to the left of the pinned Charts subtree.
#[gpui::test]
fn persisted_horizontal_split_is_repaired_before_a_pinned_subtree(cx: &mut gpui::TestAppContext) {
    let window = cx.add_window(|_, _| DockTestHarness);
    cx.update_window(window.into(), |_, window, cx| {
        let dock = cx.new(|_| {
            let mut dock = DockArea::test_with_center(DockItem::Tabs {
                items: vec![panel("chart"), panel("report")],
                active_ix: 0,
            });
            dock.pinned_leading_panels = vec!["chart".into()];
            dock
        });
        let stale = DockTopologyByName {
            center: DockTopologyNode::Split {
                horizontal: true,
                items: vec![
                    DockTopologyNode::Panel {
                        name: "report".into(),
                    },
                    DockTopologyNode::Panel {
                        name: "chart".into(),
                    },
                ],
                sizes: vec![Some(180.0), None],
            },
            left: None,
            right: None,
            bottom: None,
        };

        dock.update(cx, |dock, cx| {
            assert!(dock.apply_topology_by_name(&stale, Vec::new(), window, cx));
        });
        let DockItem::Split { items, sizes, .. } = &dock.read(cx).center else {
            panic!("repaired persisted topology must remain a split");
        };
        assert!(items[0].find_panel_named("chart", cx).is_some());
        assert!(items[1].find_panel_named("report", cx).is_some());
        assert_eq!(sizes, &vec![None, Some(180.0)]);
    })
    .unwrap();
}

/// Catches making `dock.rs:tab_interaction_policy` exclude pinned hosts from drop targets, which
/// would make a lone Charts tab unable to accept operational tabs back into its strip.
#[test]
fn pinned_leading_tab_is_fixed_but_remains_a_drop_target() {
    let policy = tab_interaction_policy(true, true, true);
    assert!(!policy.draggable, "the pinned Charts tab must stay fixed");
    assert!(
        policy.accepts_drop,
        "the pinned Charts host must accept tabs inserted after the pinned prefix"
    );
    assert!(
        !policy.detachable,
        "the pinned Charts tab must stay attached"
    );
}

/// Catches omitting the pinned guard from the header close control, which would leave a
/// visibly dead × on the pinned leading tab — close is already a no-op for that panel.
#[test]
fn pinned_active_panel_hides_the_close_control() {
    assert!(
        close_control_shown(true, true, true, false),
        "an unpinned closable panel must still show the close control"
    );
    assert!(
        !close_control_shown(true, true, true, true),
        "a pinned closable panel must not show a dead close control"
    );
}

/// Catches splitting the zoom glyph and tooltip onto separate conditions, which would label
/// a maximize button "restore" after the panel has already filled the dock.
#[test]
fn zoom_control_pairs_the_glyph_with_its_tooltip() {
    let tooltips = DockPanelControlTooltips {
        zoom_in: Some("Zoom the panel to fill the dock".into()),
        zoom_out: Some("Restore the normal layout".into()),
        ..Default::default()
    };
    let (glyph, tip) = zoom_control(true, &tooltips);
    assert_eq!(
        glyph, "\u{25A1}",
        "zoomed panel must show the restore square"
    );
    assert_eq!(
        tip.as_deref(),
        Some("Restore the normal layout"),
        "zoomed panel must use zoom_out, not zoom_in"
    );
    let (glyph, tip) = zoom_control(false, &tooltips);
    assert_eq!(
        glyph, "\u{25A3}",
        "unzoomed panel must show the maximize square"
    );
    assert_eq!(
        tip.as_deref(),
        Some("Zoom the panel to fill the dock"),
        "unzoomed panel must use zoom_in, not zoom_out"
    );
}

/// Catches leaving split drop zones at the top of a headed slot, which would steal tab drops
/// from the header so a dragged panel cannot land back on the strip.
#[test]
fn split_drop_header_inset_clears_the_tab_header() {
    let tokens = MoonThemeTokens::default();
    assert_eq!(
        tab_header_height(&tokens),
        tokens.fit_height(29.0, 13.0, 8.0)
    );
    assert_eq!(
        DockArea::split_drop_header_inset(true, &tokens),
        tab_header_height(&tokens)
    );
    assert_eq!(DockArea::split_drop_header_inset(false, &tokens), 0.0);
}

// ---- Theme skin: what a panel, a tile and the gap between panels paint ----

use super::{
    TileFacet,
    tab_panel::{PanelFacet, PanelPlacement},
};
use crate::{
    ElementExt as _, Root,
    moon::{MoonFacetKind, MoonPalette, MoonSkin, MoonTheme, MoonThemeConfig, facet, rgba_from},
};
use gpui::{
    AnyWindowHandle, AtlasKey, AtlasTextureId, AtlasTextureKind, AtlasTile, Background, BoxShadow,
    DevicePixels, HeadlessAppContext, MonochromeSprite, NoopTextSystem, Pixels, PlatformAtlas,
    PlatformHeadlessRenderer, Point, Quad, ScaledPixels, Scene, Shadow, Size, TileId,
    linear_color_stop, linear_gradient, transparent_black,
};
use std::{borrow::Cow, sync::Arc};

const ALL_POLICIES: [MoonBackgroundPolicy; 3] = [
    MoonBackgroundPolicy::Opaque,
    MoonBackgroundPolicy::Transparent,
    MoonBackgroundPolicy::NoFill,
];

const ALL_PLACEMENTS: [PanelPlacement; 3] = [
    PanelPlacement::Standalone,
    PanelPlacement::Docked,
    PanelPlacement::Floating,
];

/// The highlight a slab carries along its top edge on a dark palette, written out rather than
/// taken from `skin.rs`: one pixel down, no blur, inside the slab.
fn slab_top_highlight(p: MoonPalette) -> BoxShadow {
    BoxShadow {
        color: rgba_from(p.overlay, 0.12),
        offset: point(px(0.0), px(1.0)),
        blur_radius: px(0.0),
        spread_radius: px(0.0),
        inset: true,
    }
}

/// Theme tokens for `palette` drawn with `skin`, at the default scale.
fn skin_tokens(palette: MoonPalette, skin: MoonSkin) -> MoonThemeTokens {
    MoonThemeTokens {
        palette,
        skin,
        ..MoonThemeTokens::default()
    }
}

/// The sheen a faceted header lays over its surface, written out rather than taken from
/// `tab_panel.rs`.
fn header_sheen(p: MoonPalette) -> Background {
    linear_gradient(
        180.0,
        linear_color_stop(rgba_from(p.overlay, 0.05), 0.0),
        linear_color_stop(rgba_from(p.overlay, 0.0), 1.0),
    )
}

/// Catches `tab_panel.rs:PanelFacet::resolve` or `dock.rs:TileFacet::resolve` ignoring the skin:
/// every flat theme would get gradient panels, rounded corners and shadows it never asked for.
#[test]
fn the_flat_skin_resolves_no_panel_or_tile_facet() {
    for palette in [
        MoonPalette::TERMINAL,
        MoonPalette::LIGHT,
        MoonPalette::GRAPHITE,
        MoonPalette::OBSIDIAN,
    ] {
        let tokens = skin_tokens(palette, MoonSkin::Flat);
        for root in ALL_POLICIES {
            for content in ALL_POLICIES {
                for placement in ALL_PLACEMENTS {
                    assert_eq!(
                        PanelFacet::resolve(
                            &tokens,
                            placement,
                            root,
                            MoonBackgroundPolicy::Opaque,
                            content
                        ),
                        None
                    );
                }
            }
            assert_eq!(TileFacet::resolve(&tokens, root), None);
        }
    }
}

/// Catches `tab_panel.rs:PanelFacet::resolve` keying the slab on the root policy alone. A host
/// that leaves the dock unfilled so a chart can show — every panel root is `NoFill` there —
/// would get no slab on its ordinary, opaque panels, which is the whole look of the skin.
///
/// Also catches a docked slab keeping the shadows it casts: the slot beside it may hold a
/// see-through panel, and a shadow cast over that slot would darken the chart it shows.
#[test]
fn a_panel_with_an_opaque_body_is_one_slab_and_casts_a_shadow_only_on_its_own() {
    let p = MoonPalette::OBSIDIAN;
    let tokens = skin_tokens(p, MoonSkin::Facet);
    let slab = facet(MoonFacetKind::Slab, &tokens);

    for (root, content) in [
        (MoonBackgroundPolicy::NoFill, MoonBackgroundPolicy::Opaque),
        (MoonBackgroundPolicy::Opaque, MoonBackgroundPolicy::Opaque),
        (MoonBackgroundPolicy::Opaque, MoonBackgroundPolicy::NoFill),
    ] {
        let alone = PanelFacet::resolve(
            &tokens,
            PanelPlacement::Standalone,
            root,
            MoonBackgroundPolicy::Opaque,
            content,
        )
        .expect("the Facet skin resolves a panel facet");
        assert_eq!(alone.root_fill, Some(slab.fill), "{root:?}/{content:?}");
        assert_eq!(
            alone.root_shadows, slab.shadows,
            "a panel on its own keeps the whole slab"
        );

        let panel = PanelFacet::resolve(
            &tokens,
            PanelPlacement::Docked,
            root,
            MoonBackgroundPolicy::Opaque,
            content,
        )
        .expect("the Facet skin resolves a panel facet");

        assert_eq!(panel.root_fill, Some(slab.fill), "{root:?}/{content:?}");
        assert_eq!(panel.edge, slab.edge);
        assert_eq!(
            panel.root_shadows,
            vec![slab_top_highlight(p)],
            "a docked slab keeps its top highlight and casts nothing outside itself"
        );
        assert_eq!(panel.radius, 8.0, "the container radius of the theme");
        assert_eq!(
            panel.header_fill,
            Some(header_sheen(p)),
            "the header is a sheen over the slab, not the flat `panel` fill"
        );
        assert_eq!(panel.header_overlay, None);
        assert_eq!(
            panel.header_radius, 7.0,
            "the header starts inside the one-pixel edge"
        );
        assert_eq!(panel.header_rule, rgba_from(p.overlay, 0.11));
        assert!(
            !panel.body_keeps_policy_fill,
            "the body paints nothing, so the slab shows through it"
        );
    }
}

/// Catches `tab_panel.rs:PanelFacet::resolve` giving a see-through panel the slab fill or the
/// slab's outer shadows. GPUI paints a shadow under the whole of its element, so either one
/// would cover the GPU chart canvas that such a panel exists to show.
#[test]
fn a_see_through_panel_takes_the_slab_on_its_header_only() {
    let p = MoonPalette::OBSIDIAN;
    let tokens = skin_tokens(p, MoonSkin::Facet);
    let slab = facet(MoonFacetKind::Slab, &tokens);

    for policy in [
        MoonBackgroundPolicy::NoFill,
        MoonBackgroundPolicy::Transparent,
    ] {
        for placement in [PanelPlacement::Docked, PanelPlacement::Standalone] {
            let panel = PanelFacet::resolve(
                &tokens,
                placement,
                policy,
                MoonBackgroundPolicy::Opaque,
                policy,
            )
            .expect("the Facet skin resolves a panel facet");

            assert_eq!(
                panel.root_fill, None,
                "{placement:?} {policy:?} body must stay unpainted"
            );
            assert!(
                panel.body_keeps_policy_fill,
                "the body is left to its policy, which paints nothing"
            );
            assert_eq!(
                panel.root_shadows,
                vec![slab_top_highlight(p)],
                "only the inset highlight: no shadow that falls outside the panel"
            );
            assert_eq!(panel.edge, slab.edge);
            assert_eq!(
                panel.header_fill,
                Some(slab.fill),
                "the header alone carries the slab"
            );
            assert_eq!(panel.header_overlay, Some(header_sheen(p)));
        }

        let bare_header = PanelFacet::resolve(
            &tokens,
            PanelPlacement::Docked,
            policy,
            MoonBackgroundPolicy::NoFill,
            policy,
        )
        .expect("the Facet skin resolves a panel facet");
        assert_eq!(
            (bare_header.header_fill, bare_header.header_overlay),
            (None, None),
            "a header that asked for no fill gets none"
        );
    }
}

/// Catches `dock.rs:TileFacet::resolve` and `tab_panel.rs:PanelFacet::resolve` both painting a
/// surface for a floating tile — a slab inside a popup — or neither, and catches a see-through
/// tile taking the popup's fill or its outer shadows over the canvas behind it.
#[test]
fn a_floating_tile_is_a_popup_and_the_panel_inside_paints_no_surface() {
    let p = MoonPalette::OBSIDIAN;
    let tokens = skin_tokens(p, MoonSkin::Facet);
    let popup = facet(MoonFacetKind::Popup, &tokens);

    let tile = TileFacet::resolve(&tokens, MoonBackgroundPolicy::Opaque)
        .expect("the Facet skin resolves a tile facet");
    assert_eq!(tile.fill, Some(popup.fill));
    assert_eq!(tile.edge, popup.edge);
    assert_eq!(tile.shadows, popup.shadows);
    assert_eq!(tile.radius, 8.0);

    let inside = PanelFacet::resolve(
        &tokens,
        PanelPlacement::Floating,
        MoonBackgroundPolicy::NoFill,
        MoonBackgroundPolicy::Opaque,
        MoonBackgroundPolicy::Opaque,
    )
    .expect("the Facet skin resolves a panel facet");
    assert_eq!(inside.root_fill, None, "the tile carries the fill");
    assert_eq!(
        inside.edge,
        transparent_black(),
        "the tile carries the edge"
    );
    assert_eq!(inside.root_shadows, Vec::new());
    assert_eq!(inside.header_fill, Some(header_sheen(p)));
    assert_eq!(
        inside.header_radius, 6.0,
        "inside the tile's edge and the panel's own unpainted one"
    );
    assert!(!inside.body_keeps_policy_fill);

    for policy in [
        MoonBackgroundPolicy::NoFill,
        MoonBackgroundPolicy::Transparent,
    ] {
        let tile = TileFacet::resolve(&tokens, policy).expect("the Facet skin resolves a tile");
        assert_eq!(tile.fill, None, "{policy:?} tile must stay unpainted");
        assert_eq!(tile.edge, popup.edge);
        assert!(
            !tile.shadows.is_empty() && tile.shadows.iter().all(|shadow| shadow.inset),
            "only the inset highlight: {:?}",
            tile.shadows
        );

        let inside = PanelFacet::resolve(
            &tokens,
            PanelPlacement::Floating,
            MoonBackgroundPolicy::NoFill,
            MoonBackgroundPolicy::Opaque,
            policy,
        )
        .expect("the Facet skin resolves a panel facet");
        assert_eq!(inside.root_fill, None);
        assert_eq!(
            inside.header_fill,
            Some(popup.fill),
            "the header of a see-through tile carries the popup surface"
        );
        assert!(inside.body_keeps_policy_fill);
    }
}

/// The quads, shadows and icons of the last rendered scene.
#[derive(Default)]
struct RecordedScene {
    quads: Vec<Quad>,
    icons: Vec<MonochromeSprite>,
    shadows: Vec<Shadow>,
}

impl RecordedScene {
    /// Return the fills painted at `probe`, bottom to top: every quad that covers the point
    /// with a background that is not fully transparent.
    fn fills_at(&self, probe: Point<ScaledPixels>) -> Vec<Background> {
        self.quads
            .iter()
            .filter(|quad| {
                !quad.background.is_transparent()
                    && quad.bounds.contains(&probe)
                    && quad.content_mask.bounds.contains(&probe)
            })
            .map(|quad| quad.background)
            .collect()
    }

    /// Return the shadows that can reach `probe`.
    ///
    /// A shadow outside its element reaches three blur radii past its own rectangle and is
    /// painted under the whole of it. A shadow inside its element covers the element except the
    /// hole, which is that rectangle shrunk by the same margin.
    fn shadows_at(&self, probe: Point<ScaledPixels>) -> Vec<&Shadow> {
        self.shadows
            .iter()
            .filter(|shadow| {
                let reach = 3.0 * shadow.blur_radius.0;
                shadow.content_mask.bounds.contains(&probe)
                    && if shadow.inset == 0 {
                        shadow.bounds.dilate(ScaledPixels(reach)).contains(&probe)
                    } else {
                        shadow.element_bounds.contains(&probe)
                            && !shadow.bounds.dilate(ScaledPixels(-reach)).contains(&probe)
                    }
            })
            .collect()
    }
}

/// Records the primitives a headless window submits, without rasterizing them.
struct SkinSceneRecorder(Rc<RefCell<RecordedScene>>);

impl PlatformHeadlessRenderer for SkinSceneRecorder {
    /// Record the scene; image output is intentionally unsupported.
    fn render_scene_to_image(
        &mut self,
        scene: &Scene,
        size: Size<DevicePixels>,
    ) -> anyhow::Result<image::RgbaImage> {
        self.render_scene(scene, size)?;
        anyhow::bail!("scene recorder does not rasterize images")
    }

    /// Replace the preceding frame, so assertions inspect the final submission only.
    fn render_scene(&mut self, scene: &Scene, _size: Size<DevicePixels>) -> anyhow::Result<()> {
        self.0.replace(RecordedScene {
            quads: scene.quads.clone(),
            icons: scene.monochrome_sprites.clone(),
            shadows: scene.shadows.clone(),
        });
        Ok(())
    }

    /// Icons keep their place and colour in the scene without real textures.
    fn sprite_atlas(&self) -> Arc<dyn PlatformAtlas> {
        Arc::new(BlankTileAtlas)
    }
}

/// Answers every sprite with one blank tile, so the scene records where icons are painted.
struct BlankTileAtlas;

impl PlatformAtlas for BlankTileAtlas {
    /// Hand out the blank tile without rasterizing anything.
    fn get_or_insert_with<'a>(
        &self,
        _key: &AtlasKey,
        _build: &mut dyn FnMut() -> anyhow::Result<Option<(Size<DevicePixels>, Cow<'a, [u8]>)>>,
    ) -> anyhow::Result<Option<AtlasTile>> {
        Ok(Some(AtlasTile {
            texture_id: AtlasTextureId {
                index: 0,
                kind: AtlasTextureKind::Monochrome,
            },
            tile_id: TileId(0),
            padding: 0,
            bounds: Bounds {
                origin: Point::default(),
                size: size(DevicePixels(16), DevicePixels(16)),
            },
        }))
    }

    /// Nothing was stored, so there is nothing to remove.
    fn remove(&self, _key: &AtlasKey) {}
}

/// Build a headed panel that reports where its body was painted.
fn probed_panel(
    name: &'static str,
    policy: MoonBackgroundPolicy,
    body: Rc<Cell<Bounds<Pixels>>>,
) -> Rc<dyn PanelView> {
    Rc::new(
        MoonDockPanel::new(name, name, move |_, _| {
            let body = body.clone();
            div()
                .size_full()
                .on_prepaint(move |bounds, _, _| body.set(bounds))
                .into_any_element()
        })
        .background_policy(policy)
        .show_dock_header(true),
    )
}

/// Draw `frames` frames, so prepaint captures settle before the scene is read.
fn pump_frames(cx: &mut HeadlessAppContext, window: AnyWindowHandle, frames: usize) {
    for _ in 0..frames {
        cx.update_window(window, |_, window, cx| {
            window.refresh();
            window.draw(cx).clear();
        })
        .expect("headless frame must draw");
        cx.run_until_parked();
    }
}

/// Unconditionally underlining the selected tab leaves an accent mark under empty padding.
/// A labeled tab must still paint both fading ends of its underline.
#[test]
fn dock_selected_tab_omits_the_underline_for_an_empty_label() {
    let counts = [
        MoonThemeConfig::moon_terminal(),
        MoonThemeConfig::moon_light(),
    ]
    .map(|config| {
        let scene = Rc::new(RefCell::new(RecordedScene::default()));
        let recorded = scene.clone();
        let mut cx = HeadlessAppContext::with_platform(
            Arc::new(NoopTextSystem::new()),
            Arc::new(()),
            move || Some(Box::new(SkinSceneRecorder(recorded.clone()))),
        );
        cx.update(crate::init);
        cx.update(|cx| MoonTheme::install_config(config, cx));
        let accent = cx.update(|cx| MoonPalette::active(cx).accent);
        let fades = [(0.0, 1.0), (1.0, 0.0)].map(|(start, end)| {
            linear_gradient(
                90.0,
                linear_color_stop(rgba_from(accent, start), 0.0),
                linear_color_stop(rgba_from(accent, end), 1.0),
            )
        });
        ["", "Summary"].map(|label| {
            let window = cx
                .open_window(size(px(480.0), px(240.0)), |_, cx| {
                    let first = Rc::new(cx.new(|_| CustomTitlePanel(label)));
                    cx.new(|_| StandaloneTabHarness {
                        first,
                        second: panel("Notes"),
                    })
                })
                .unwrap();
            pump_frames(&mut cx, window.into(), 2);
            let _ = cx.capture_screenshot(window.into());
            let quads = std::mem::take(&mut scene.borrow_mut().quads);
            assert!(!quads.is_empty(), "the dock must submit a fresh frame");
            fades.map(|fade| quads.iter().filter(|q| q.background == fade).count())
        })
    });
    assert_eq!(counts, [[[0, 0], [1, 1]]; 2]);
}

/// Catches adding a fill or a trailing border to a pinned tab, which makes the inactive
/// first tab appear selected alongside the active second tab.
#[test]
fn dock_pinning_an_inactive_tab_preserves_its_fills_and_borders() {
    for config in [
        MoonThemeConfig::moon_terminal(),
        MoonThemeConfig::moon_light(),
    ] {
        let scene = Rc::new(RefCell::new(RecordedScene::default()));
        let recorded = scene.clone();
        let mut cx = HeadlessAppContext::with_platform(
            Arc::new(NoopTextSystem::new()),
            Arc::new(()),
            move || Some(Box::new(SkinSceneRecorder(recorded.clone()))),
        );
        cx.update(crate::init);
        cx.update(|cx| MoonTheme::install_config(config, cx));
        let window = cx
            .open_window(size(px(480.0), px(240.0)), |window, cx| {
                let dock = cx.new(|cx| DockArea::new("paint", None, window, cx));
                dock.update(cx, |dock, cx| {
                    dock.set_center(
                        DockItem::Tabs {
                            items: vec![panel("first"), panel("second")],
                            active_ix: 1,
                        },
                        window,
                        cx,
                    );
                });
                cx.new(|_| DockEntityHarness { dock })
            })
            .unwrap();
        let paint = |cx: &mut HeadlessAppContext| {
            pump_frames(cx, window.into(), 2);
            // The recorder receives the submitted scene instead of producing a bitmap.
            let _ = cx.capture_screenshot(window.into());
            let quads = std::mem::take(&mut scene.borrow_mut().quads);
            assert!(!quads.is_empty(), "the dock must submit a fresh frame");
            quads
                .into_iter()
                .map(|q| (q.bounds, q.background, q.border_widths, q.border_color))
                .collect::<Vec<_>>()
        };
        let ordinary = paint(&mut cx);
        cx.update(|cx| {
            window
                .update(cx, |view, _, cx| {
                    view.dock.update(cx, |dock, cx| {
                        dock.set_pinned_leading_panels(vec!["first".into()], cx);
                    });
                })
                .unwrap();
        });
        assert_eq!(paint(&mut cx), ordinary);
    }
}

/// Catches `tab_panel.rs:TabPanel::render` or `dock.rs:DockArea::render_item` painting over the
/// body of a see-through panel under the Facet skin — a slab fill, a body fill or a shadow —
/// which would hide the GPU chart canvas a chart host shows through it. Also catches the Flat
/// skin losing a fill it has always painted: the panel body, the header or the strip between
/// two panels.
///
/// The dock is set up as a chart host sets it up: the window root, the dock and every panel
/// root are `NoFill`, and only a panel's own policy decides whether its body is painted.
#[test]
fn a_see_through_panel_body_stays_unpainted_and_the_gap_opens_only_under_the_facet_skin() {
    for (name, config) in [
        ("flat", MoonThemeConfig::moon_terminal()),
        ("facet", MoonThemeConfig::moon_obsidian()),
    ] {
        let scene = Rc::new(RefCell::new(RecordedScene::default()));
        let recorded = scene.clone();
        let mut cx = HeadlessAppContext::with_platform(
            Arc::new(NoopTextSystem::new()),
            Arc::new(()),
            move || Some(Box::new(SkinSceneRecorder(recorded.clone()))),
        );
        cx.update(crate::init);
        cx.update(|cx| MoonTheme::install_config(config.clone(), cx));
        let tokens = cx.update(|cx| MoonTheme::active_tokens(cx));
        let p = tokens.palette;
        let faceted = tokens.skin.is_facet();
        assert_eq!(faceted, name == "facet", "{name}: the theme under test");

        let opaque_body = Rc::new(Cell::new(Bounds::default()));
        let chart_body = Rc::new(Cell::new(Bounds::default()));
        let window = cx
            .open_window(size(px(800.0), px(600.0)), {
                let opaque_body = opaque_body.clone();
                let chart_body = chart_body.clone();
                move |window, cx| {
                    let dock = cx.new(|cx| {
                        DockArea::new("skin-dock", None, window, cx)
                            .background_policy(MoonBackgroundPolicy::NoFill)
                            .tab_background_policy(MoonBackgroundPolicy::NoFill)
                    });
                    dock.update(cx, |dock, cx| {
                        dock.set_center(
                            DockItem::Split {
                                horizontal: true,
                                items: vec![
                                    DockItem::Panel(probed_panel(
                                        "orders",
                                        MoonBackgroundPolicy::Opaque,
                                        opaque_body,
                                    )),
                                    DockItem::Panel(probed_panel(
                                        "chart",
                                        MoonBackgroundPolicy::NoFill,
                                        chart_body,
                                    )),
                                ],
                                sizes: vec![Some(300.0), None],
                            },
                            window,
                            cx,
                        );
                    });
                    let view = cx.new(|_| DockEntityHarness { dock });
                    cx.new(|cx| {
                        Root::new(view, window, cx)
                            .bordered(false)
                            .background_policy(MoonBackgroundPolicy::NoFill)
                    })
                }
            })
            .expect("headless window must open");

        pump_frames(&mut cx, window.into(), 4);
        let scale = cx
            .update_window(window.into(), |_, window, _| window.scale_factor())
            .expect("headless window must report its scale");
        // The recorder only fires on a render pass; a plain draw never reaches it.
        let _ = cx.capture_screenshot(window.into());
        let scene = scene.borrow();

        let opaque = opaque_body.get();
        let chart = chart_body.get();
        assert!(
            opaque.size.width > px(100.0) && chart.size.width > px(100.0),
            "{name}: both panel bodies must have been painted: {opaque:?} {chart:?}"
        );
        assert!(
            chart.left() > opaque.right(),
            "{name}: the chart sits right of the gap"
        );
        let header_height = px(tab_header_height(&tokens));
        let chart_center = chart.center().scale(scale);
        let chart_header = point(chart.center().x, chart.top() - header_height / 2.0).scale(scale);
        let opaque_center = opaque.center().scale(scale);
        let gap = point((opaque.right() + chart.left()) / 2.0, opaque.center().y).scale(scale);

        assert_eq!(
            scene.fills_at(chart_center),
            Vec::new(),
            "{name}: nothing may be filled over the body of a see-through panel"
        );
        let over_chart = scene.shadows_at(chart_center);
        assert!(
            over_chart.is_empty(),
            "{name}: no shadow may fall over the body of a see-through panel: {over_chart:?}"
        );

        let slab = facet(MoonFacetKind::Slab, &tokens);
        let flat = |color: u32, alpha: f32| Background::from(rgba_from(color, alpha));
        // Shadows cast by something the size of a panel, as (inside, outside) counts. The glow
        // under an active tab is a shadow too, under either skin, and is not one of these.
        let panel_side = 100.0 * scale;
        let panel_shadows = scene.shadows.iter().filter(|shadow| {
            shadow.element_bounds.size.width.0 > panel_side
                && shadow.element_bounds.size.height.0 > panel_side
        });
        let (inside, outside): (Vec<&Shadow>, Vec<&Shadow>) =
            panel_shadows.partition(|shadow| shadow.inset != 0);
        if faceted {
            assert_eq!(
                (inside.len(), outside.len()),
                (2, 0),
                "{name}: each panel is lit along its top, and a docked panel casts no shadow"
            );
            assert_eq!(
                scene.fills_at(opaque_center),
                vec![slab.fill],
                "{name}: an opaque panel is one slab, and its body adds no fill over it"
            );
            assert_eq!(
                scene.fills_at(chart_header).first(),
                Some(&slab.fill),
                "{name}: the header of a see-through panel carries the slab"
            );
            assert_eq!(
                scene.fills_at(gap),
                Vec::new(),
                "{name}: the gap between two slabs shows what lies behind the dock"
            );
        } else {
            let over_opaque = scene.fills_at(opaque_center);
            assert_eq!(
                over_opaque.last(),
                Some(&flat(p.shell, 1.0)),
                "{name}: the body paints `shell`: {over_opaque:?}"
            );
            assert_eq!(
                scene.fills_at(chart_header),
                vec![flat(p.panel, 1.0)],
                "{name}: the header paints `panel`"
            );
            assert_eq!(
                scene.fills_at(gap).first(),
                Some(&flat(p.shell, 1.0)),
                "{name}: the strip between two panels paints `shell`"
            );
            assert_eq!(
                (inside.len(), outside.len()),
                (0, 0),
                "{name}: a flat panel casts no shadow"
            );
        }
    }
}

/// Describe a dock node's structure as text: panel names, tab index, tile metas and split sizes.
fn dock_shape(item: &DockItem, cx: &gpui::App) -> String {
    let names = |panels: &[Rc<dyn PanelView>]| {
        panels
            .iter()
            .map(|panel| panel.panel_name(cx).to_string())
            .collect::<Vec<_>>()
            .join(",")
    };
    match item {
        DockItem::Empty => "empty".to_string(),
        DockItem::Panel(panel) => panel.panel_name(cx).to_string(),
        DockItem::Tabs { items, active_ix } => format!("tabs[{}]@{active_ix}", names(items)),
        DockItem::Tiles { items, metas } => format!(
            "tiles[{}]{:?}",
            names(items),
            metas
                .iter()
                .map(|meta| (meta.x, meta.y, meta.w, meta.h, meta.z_index))
                .collect::<Vec<_>>()
        ),
        DockItem::Split {
            horizontal,
            items,
            sizes,
        } => format!(
            "split-{}[{}]{sizes:?}",
            if *horizontal { "h" } else { "v" },
            items
                .iter()
                .map(|item| dock_shape(item, cx))
                .collect::<Vec<_>>()
                .join(",")
        ),
    }
}

/// Catches `dock/tree.rs:DockItem::take_panel_named` or `extract_panels_named` reshaping what
/// survives a removal: an emptied container must collapse to `Empty` and a lone survivor to its
/// bare node, the active tab must clamp into range, tiles and splits must keep each survivor's own
/// meta or size (a missing tile meta takes the method's fallback), and duplicates must come back
/// in the order each method promises.
#[gpui::test]
fn removing_a_named_panel_collapses_tabs_tiles_and_splits(cx: &mut gpui::TestAppContext) {
    cx.update(|cx| {
        let meta = |ix: usize| TileMeta {
            x: 1.0,
            y: 2.0,
            w: 30.0,
            h: 40.0,
            z_index: ix,
        };
        let custom_fallback = |ix: usize| TileMeta {
            x: 7.0,
            y: 8.0,
            w: 90.0,
            h: 60.0,
            z_index: ix,
        };
        let take = |item: DockItem| {
            let (item, taken) = item.take_panel_named("x", cx);
            (dock_shape(&item, cx), taken)
        };
        let extract = |item: DockItem| {
            let (item, removed) = item.extract_panels_named("x", cx, custom_fallback);
            (dock_shape(&item, cx), removed)
        };

        let tabs = |items: Vec<Rc<dyn PanelView>>, active_ix| DockItem::Tabs { items, active_ix };
        for (item, expected) in [
            (
                tabs(vec![panel("a"), panel("x"), panel("b")], 2),
                "tabs[a,b]@1",
            ),
            (
                tabs(vec![panel("x"), panel("a"), panel("b")], 0),
                "tabs[a,b]@0",
            ),
            (tabs(vec![panel("x"), panel("a")], 1), "a"),
            (tabs(vec![panel("x"), panel("x")], 0), "empty"),
        ] {
            assert_eq!(take(item.clone()).0, expected);
            assert_eq!(extract(item).0, expected);
        }

        let tiles = DockItem::Tiles {
            items: vec![panel("a"), panel("x"), panel("b")],
            metas: vec![meta(0)],
        };
        assert_eq!(
            take(tiles.clone()).0,
            "tiles[a,b][(1.0, 2.0, 30.0, 40.0, 0), (48.0, 48.0, 320.0, 200.0, 2)]"
        );
        assert_eq!(
            extract(tiles).0,
            "tiles[a,b][(1.0, 2.0, 30.0, 40.0, 0), (7.0, 8.0, 90.0, 60.0, 2)]"
        );
        let lone_tile = DockItem::Tiles {
            items: vec![panel("x"), panel("a")],
            metas: vec![meta(0), meta(1)],
        };
        assert_eq!(take(lone_tile.clone()).0, "a");
        assert_eq!(extract(lone_tile).0, "a");
        let empty_tiles = DockItem::Tiles {
            items: vec![panel("x")],
            metas: Vec::new(),
        };
        assert_eq!(take(empty_tiles.clone()).0, "empty");
        assert_eq!(extract(empty_tiles).0, "empty");

        let split = DockItem::Split {
            horizontal: true,
            items: vec![
                DockItem::Panel(panel("x")),
                tabs(vec![panel("a"), panel("x"), panel("b")], 1),
                DockItem::Panel(panel("c")),
            ],
            sizes: vec![Some(1.0), Some(2.0)],
        };
        assert_eq!(
            take(split.clone()).0,
            "split-h[tabs[a,b]@1,c][Some(2.0), None]"
        );
        assert_eq!(extract(split).0, "split-h[tabs[a,b]@1,c][Some(2.0), None]");
        let lone_split = DockItem::Split {
            horizontal: false,
            items: vec![DockItem::Panel(panel("x")), DockItem::Panel(panel("a"))],
            sizes: vec![Some(1.0), Some(2.0)],
        };
        assert_eq!(take(lone_split.clone()).0, "a");
        assert_eq!(extract(lone_split).0, "a");
        let empty_split = DockItem::Split {
            horizontal: false,
            items: vec![DockItem::Panel(panel("x")), DockItem::Empty],
            sizes: Vec::new(),
        };
        assert_eq!(take(empty_split.clone()).0, "empty");
        assert_eq!(extract(empty_split).0, "empty");

        // Duplicates: `take` keeps the last match of a leaf and the first child that matched;
        // `extract` returns every occurrence in tree order.
        let (x1, x2, x3) = (panel("x"), panel("x"), panel("x"));
        let duplicates = DockItem::Split {
            horizontal: true,
            items: vec![
                DockItem::Tabs {
                    items: vec![x1.clone(), x2.clone(), panel("a")],
                    active_ix: 0,
                },
                DockItem::Panel(x3.clone()),
            ],
            sizes: Vec::new(),
        };
        let (shape, taken) = take(duplicates.clone());
        assert_eq!(shape, "a");
        assert!(Rc::ptr_eq(&taken.expect("a match is taken"), &x2));
        let (shape, removed) = extract(duplicates);
        assert_eq!(shape, "a");
        assert_eq!(removed.len(), 3);
        for (removed, expected) in removed.iter().zip([&x1, &x2, &x3]) {
            assert!(Rc::ptr_eq(removed, expected));
        }
        assert!(take(DockItem::Panel(panel("a"))).1.is_none());
    });
}

// ---- The add button after the last tab ----

/// Build a strip of `count` synthetic panels named `p0`, `p1` and so on, `p1` in front, each with
/// every built-in header control.
fn numbered_tabs(count: usize) -> DockItem {
    const NAMES: [&str; 9] = ["p0", "p1", "p2", "p3", "p4", "p5", "p6", "p7", "p8"];
    DockItem::Tabs {
        items: NAMES[..count]
            .iter()
            .map(|name| {
                let panel = MoonDockPanel::new(*name, *name, |_, _| div().into_any_element());
                Rc::new(panel.detachable(true)) as Rc<dyn PanelView>
            })
            .collect(),
        active_ix: 1,
    }
}

/// Hosts a dock and counts the mouse presses that get through it to the element behind.
struct AddTabHarness {
    dock: Entity<DockArea>,
    presses: Rc<Cell<usize>>,
}

impl gpui::Render for AddTabHarness {
    /// Render the dock over a press-counting backdrop.
    fn render(&mut self, _window: &mut Window, _cx: &mut Context<Self>) -> impl gpui::IntoElement {
        let presses = self.presses.clone();
        div()
            .size_full()
            .on_mouse_down(gpui::MouseButton::Left, move |_, _, _| {
                presses.set(presses.get() + 1)
            })
            .child(self.dock.clone())
    }
}

/// One dock in a test window of 300 by 240 pixels, with everything it reports.
struct AddTabProbe {
    dock: Entity<DockArea>,
    /// Names and position of every add request.
    requests: Rc<RefCell<Vec<(Vec<SharedString>, Point<Pixels>)>>>,
    /// Number of every other dock event.
    other_events: Rc<Cell<usize>>,
    presses: Rc<Cell<usize>>,
    cx: VisualTestContext,
}

impl AddTabProbe {
    /// Open a window with `config` whose dock named `add` shows `center`.
    fn open(config: MoonThemeConfig, center: DockItem, cx: &mut gpui::TestAppContext) -> Self {
        cx.update(crate::init);
        cx.update(|cx| MoonTheme::install_config(config, cx));
        let requests = Rc::new(RefCell::new(Vec::new()));
        let other_events = Rc::new(Cell::new(0));
        let presses = Rc::new(Cell::new(0));
        let window = cx.open_window(size(px(300.0), px(240.0)), {
            let (requests, other_events) = (requests.clone(), other_events.clone());
            let presses = presses.clone();
            move |window, cx| {
                let dock = cx.new(|cx| DockArea::new("add", None, window, cx));
                dock.update(cx, |dock, cx| dock.set_center(center, window, cx));
                cx.subscribe(&dock, move |_, _, event: &DockEvent, _| match event {
                    DockEvent::AddTabRequested { panels, position } => {
                        requests.borrow_mut().push((panels.clone(), *position))
                    }
                    _ => other_events.set(other_events.get() + 1),
                })
                .detach();
                AddTabHarness { dock, presses }
            }
        });
        let dock = window
            .update(cx, |harness, _, _| harness.dock.clone())
            .expect("the harness window must stay open");
        let cx = VisualTestContext::from_window(window.into(), cx);
        Self {
            dock,
            requests,
            other_events,
            presses,
            cx,
        }
    }

    /// Change the dock, then draw it.
    fn update(&mut self, change: impl FnOnce(&mut DockArea, &mut Window, &mut Context<DockArea>)) {
        let dock = self.dock.clone();
        self.cx
            .update(|window, cx| dock.update(cx, |dock, cx| change(dock, window, cx)));
        self.cx.run_until_parked();
    }

    /// Offer the add button on every strip `offered` accepts, then draw the dock.
    fn offer(&mut self, offered: impl Fn(&[SharedString]) -> bool + 'static) {
        self.update(|dock, _, cx| {
            dock.set_add_tab_predicate(Some(Rc::new(move |names, _| offered(names))), cx)
        });
    }

    /// Bounds of an element the dock must have rendered.
    fn bounds(&mut self, selector: &'static str) -> Bounds<Pixels> {
        self.cx
            .debug_bounds(selector)
            .unwrap_or_else(|| panic!("{selector} must be rendered"))
    }
}

/// Catches `tab_panel.rs:TabPanel::add_tab_button` offering the button without a host asking for
/// it, or keeping it after the host withdrew: every existing dock would grow a dead "+".
#[test]
fn dock_paints_no_add_button_unless_the_host_offers_it() {
    for config in [
        MoonThemeConfig::moon_terminal(),
        MoonThemeConfig::moon_light(),
    ] {
        let scene = Rc::new(RefCell::new(RecordedScene::default()));
        let recorded = scene.clone();
        let mut cx = HeadlessAppContext::with_platform(
            Arc::new(NoopTextSystem::new()),
            Arc::new(()),
            move || Some(Box::new(SkinSceneRecorder(recorded.clone()))),
        );
        cx.update(crate::init);
        cx.update(|cx| MoonTheme::install_config(config, cx));
        for count in [2, 9] {
            let window = cx
                .open_window(size(px(300.0), px(240.0)), |window, cx| {
                    let dock = cx.new(|cx| DockArea::new("paint", None, window, cx));
                    dock.update(cx, |dock, cx| {
                        dock.set_center(numbered_tabs(count), window, cx)
                    });
                    cx.new(|_| DockEntityHarness { dock })
                })
                .unwrap();
            let mut paint = |answer: Option<bool>| {
                cx.update(|cx| {
                    window
                        .update(cx, |view, _, cx| {
                            view.dock.update(cx, |dock, cx| {
                                let predicate = answer
                                    .map(|offered| Rc::new(move |_: &[_], _: &_| offered) as _);
                                dock.set_add_tab_predicate(predicate, cx);
                            });
                        })
                        .unwrap();
                });
                pump_frames(&mut cx, window.into(), 3);
                let _ = cx.capture_screenshot(window.into());
                let painted = scene.take();
                assert!(
                    !painted.quads.is_empty(),
                    "the dock must submit a fresh frame"
                );
                let quads = painted.quads.into_iter();
                let icons = painted.icons.into_iter();
                (
                    quads
                        .map(|q| (q.bounds, q.background, q.border_widths, q.border_color))
                        .collect::<Vec<_>>(),
                    icons.map(|i| (i.bounds, i.color)).collect::<Vec<_>>(),
                )
            };
            let ordinary = paint(None);
            assert_eq!(paint(Some(false)), ordinary, "{count} tabs, declined");
            assert_ne!(paint(Some(true)), ordinary, "{count} tabs, offered");
            assert_eq!(paint(None), ordinary, "{count} tabs, withdrawn");
        }
    }
}

/// Catches the add button drifting to the far end of the header, or being squeezed, covered or
/// pushed past the overflow chevron once the tabs no longer fit.
#[gpui::test]
fn dock_add_button_follows_the_last_tab_and_stays_whole_when_tabs_scroll(
    cx: &mut gpui::TestAppContext,
) {
    for config in [
        MoonThemeConfig::moon_terminal(),
        MoonThemeConfig::moon_light(),
    ] {
        for (count, last_tab, scrolls) in [
            (2, "add:center:tab-host:1", false),
            (9, "add:center:tab-host:8", true),
        ] {
            let mut probe = AddTabProbe::open(config.clone(), numbered_tabs(count), cx);
            let gap = probe
                .cx
                .update(|_, cx| px(MoonTheme::active_tokens(cx).ui(4.0)));
            probe.cx.run_until_parked();
            // Without the button the tabs own all the space up to the chevron.
            let plain_tabs = probe.bounds("add:center:tabs");
            let plain_chevron = probe.bounds("add:center:overflow-host");
            assert_eq!(plain_tabs.right() + gap, plain_chevron.left());

            probe.offer(|_| true);
            let add = probe.bounds("add:center:add-tab");
            let tabs = probe.bounds("add:center:tabs");
            let chevron = probe.bounds("add:center:overflow-host");
            let first_tab = probe.bounds("add:center:tab-host:0");
            let last_tab = probe.bounds(last_tab);

            assert_eq!(add.size, chevron.size, "{count} tabs: the chevron's size");
            assert_eq!(add.center().y, chevron.center().y, "{count} tabs: one line");
            assert_eq!(
                add.left(),
                tabs.right() + gap,
                "{count} tabs: after the tabs"
            );
            assert!(
                add.right() <= chevron.left(),
                "{count} tabs: before the chevron"
            );
            assert!(
                chevron.right() <= px(300.0),
                "{count} tabs: chevron in the window"
            );
            assert_eq!(
                last_tab.right() - first_tab.left() > tabs.size.width,
                scrolls,
                "{count} tabs: the case must cover the overflow it names"
            );
            if !scrolls {
                assert_eq!(
                    add.left(),
                    last_tab.right() + gap,
                    "right after the last tab"
                );
            }
            assert_eq!(chevron, plain_chevron, "{count} tabs: the chevron stays");
            assert_eq!(
                tabs.left(),
                plain_tabs.left(),
                "{count} tabs: the tabs stay"
            );

            // The narrowest side dock a user can drag to has no room left for the tabs.
            probe
                .cx
                .simulate_resize(size(px(super::DOCK_MIN_SIDE_SIZE), px(240.0)));
            probe.cx.run_until_parked();
            let narrow_add = probe.bounds("add:center:add-tab");
            let narrow_chevron = probe.bounds("add:center:overflow-host");
            assert_eq!(narrow_add.size, add.size, "{count} tabs: whole when narrow");
            assert!(
                narrow_add.right() <= narrow_chevron.left(),
                "{count} tabs: off the chevron when narrow"
            );
        }
    }
}

/// Catches a click on the add button that also selects a tab, starts a tab drag or presses
/// whatever the host has behind the dock, and a request that reports the pointer instead of the
/// button's lower corner, which would open the host's menu over the button.
#[gpui::test]
fn dock_add_button_click_only_requests_a_tab(cx: &mut gpui::TestAppContext) {
    let mut probe = AddTabProbe::open(MoonThemeConfig::moon_terminal(), numbered_tabs(3), cx);
    probe.offer(|_| true);
    let add = probe.bounds("add:center:add-tab");
    let first_tab = probe.bounds("add:center:tab-host:0");

    probe.cx.simulate_click(add.center(), Modifiers::default());
    let strip: Vec<SharedString> = vec!["p0".into(), "p1".into(), "p2".into()];
    assert_eq!(
        *probe.requests.borrow(),
        [(strip, point(add.left(), add.bottom()))]
    );

    // Pressing the button and pulling the pointer over the tabs must not pick a tab up.
    let left = gpui::MouseButton::Left;
    let none = Modifiers::default();
    probe.cx.simulate_mouse_down(add.center(), left, none);
    probe.cx.simulate_mouse_move(first_tab.center(), left, none);
    assert!(!probe.cx.update(|_, cx| cx.has_active_drag()));
    probe.cx.simulate_mouse_up(first_tab.center(), left, none);

    assert_eq!(probe.requests.borrow().len(), 1);
    assert_eq!(
        probe.other_events.get(),
        0,
        "no selection and no layout edit"
    );
    assert_eq!(probe.presses.get(), 0, "the press must end at the button");
    probe.update(|dock, _, cx| assert_eq!(dock_shape(&dock.center, cx), "tabs[p0,p1,p2]@1"));
}

/// Catches ignoring the predicate's answer per strip, and showing the button where a tab cannot
/// be added: over a zoomed panel, in a locked layout, on a floating tile.
#[gpui::test]
fn dock_add_button_appears_only_on_offered_editable_strips(cx: &mut gpui::TestAppContext) {
    let center = DockItem::Split {
        horizontal: false,
        items: vec![
            DockItem::Tabs {
                items: vec![panel("chart"), panel("depth")],
                active_ix: 0,
            },
            DockItem::Tabs {
                items: vec![panel("orders"), panel("report")],
                active_ix: 0,
            },
            DockItem::Tiles {
                items: vec![panel("tile")],
                metas: Vec::new(),
            },
        ],
        sizes: Vec::new(),
    };
    let mut probe = AddTabProbe::open(MoonThemeConfig::moon_terminal(), center, cx);
    // Every selector the button could be found under, in the order of the split, then the zoom.
    let shown = |probe: &mut AddTabProbe| {
        [
            "add:center:split:0:add-tab",
            "add:center:split:1:add-tab",
            "add:center:split:2:tile-panel:0:add-tab",
            "add:zoom:add-tab",
        ]
        .map(|selector| probe.cx.debug_bounds(selector).is_some())
    };
    // The selectors above are only evidence while the strips really carry these ids.
    probe.offer(|_| true);
    probe.bounds("add:center:split:2:tile-panel:0:tabs");
    assert_eq!(shown(&mut probe), [true, true, false, false]);

    probe.offer(|names| names.iter().any(|name| name == "orders"));
    assert_eq!(shown(&mut probe), [false, true, false, false]);

    probe.update(|dock, _, cx| dock.set_layout_editable(false, cx));
    assert_eq!(shown(&mut probe), [false; 4]);

    probe.update(|dock, window, cx| {
        dock.set_layout_editable(true, cx);
        dock.toggle_zoom_panel("orders", window, cx);
    });
    probe.bounds("add:zoom:tabs");
    assert_eq!(shown(&mut probe), [false; 4]);
}

/// Catches `dock.rs:DockArea::append_panel_to_strip` searching the center only, inserting ahead
/// of the last tab, or claiming success for a floating tile, which has no strip to append to:
/// the host would lose the panel its user picked or put it into another strip.
#[gpui::test]
fn append_panel_to_strip_reaches_the_clicked_strip_in_any_root(cx: &mut gpui::TestAppContext) {
    let mut probe = AddTabProbe::open(MoonThemeConfig::moon_terminal(), numbered_tabs(2), cx);
    probe.update(|dock, window, cx| {
        dock.bottom = Some((DockItem::Panel(panel("orders")), 100.0, true));
        dock.left = Some((
            DockItem::Tiles {
                items: vec![panel("tile")],
                metas: Vec::new(),
            },
            100.0,
            true,
        ));
        let mut append = |name, strip: &[&'static str], cx: &mut Context<DockArea>| {
            let strip: Vec<SharedString> = strip.iter().map(|name| (*name).into()).collect();
            dock.append_panel_to_strip(panel(name), &strip, window, cx)
        };
        assert!(append("news", &["orders"], cx));
        // The first name has left the dock since the click; the next one still finds the strip.
        assert!(append("assets", &["gone", "orders", "news"], cx));
        assert!(append("shapes", &["p0", "p1"], cx));
        assert!(!append("lost", &["gone"], cx));
        assert!(!append("lost", &["tile"], cx));
        let bottom = &dock.bottom.as_ref().expect("the bottom root stays").0;
        assert_eq!(dock_shape(bottom, cx), "tabs[orders,news,assets]@2");
        assert_eq!(dock_shape(&dock.center, cx), "tabs[p0,p1,shapes]@2");
    });
    assert_eq!(
        probe.other_events.get(),
        3,
        "one layout event per added panel"
    );
}
