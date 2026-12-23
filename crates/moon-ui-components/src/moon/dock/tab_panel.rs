//! Rendering implementation for the Moon dock's tab-panel adapter.

use std::{cell::Cell, rc::Rc};

use gpui::prelude::FluentBuilder as _;
use gpui::{
    App, AppContext as _, Background, Bounds, BoxShadow, ElementId, Hsla, InteractiveElement as _,
    IntoElement, MouseButton, MouseDownEvent, ParentElement as _, RenderOnce, ScrollHandle,
    SharedString, StatefulInteractiveElement as _, Styled as _, WeakEntity, Window, div,
    linear_color_stop, linear_gradient, px, transparent_black,
};

use super::{
    DockEvent, DockPanelControlTooltips, DockTabDrag, MoonTabPanelRuntimeState, TabPanel,
    close_control_shown, tab_interaction_policy,
};
use crate::{
    ElementExt as _,
    event::InteractiveElementExt as _,
    moon::{
        MOON_ICON_CARET_DOWN, MoonDropdown, MoonMenuItem, MoonSize, MoonTabStrip,
        background::MoonBackgroundPolicy,
        button::{MoonButton, MoonButtonSize, MoonButtonVariant},
        h_flex,
        skin::{MoonFacetKind, facet, fading_rule_h},
        text::MoonText,
        theme::{MoonTheme, MoonThemeTokens},
        tokens::{MoonPalette, rgba_from},
    },
};

/// Alpha of the `overlay` ink at the top of a faceted header's sheen; it fades to nothing at the
/// header's bottom edge.
const FACET_HEADER_SHEEN_ALPHA: f32 = 0.05;
/// Alpha of the `overlay` ink at the middle of the fading rule under a faceted header.
const FACET_HEADER_RULE_ALPHA: f32 = 0.11;

/// Glyph of the add button, resolved against the embedded icon assets.
const ADD_TAB_ICON: &str = "icons/plus.svg";

/// Height of a dock tab header at the active token scale.
///
/// Args:
///     tokens: Active theme tokens.
///
/// Returns:
///     The fitted header height used by both the tab strip and the split-drop inset.
pub(super) fn tab_header_height(tokens: &MoonThemeTokens) -> f32 {
    tokens.fit_band(tokens.tier_band_base(29.0, |m| m.line_height), 13.0)
}

/// Where a tab panel sits, which decides how much of a surface it paints under the Facet skin.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum PanelPlacement {
    /// On its own, outside any dock: the whole slab, the shadows it casts included.
    Standalone,
    /// In a slot of a dock, beside other panels: the slab without the shadows that fall outside
    /// it. A neighbouring slot may hold a see-through panel, and a shadow cast over that slot
    /// would darken the canvas it shows.
    Docked,
    /// Inside a floating tile, which draws the surface around the panel.
    Floating,
}

/// What a tab panel paints under the Facet skin, in place of its flat fills and solid borders.
///
/// A panel whose body is opaque is one slab: the root takes the slab fill and edge, the header
/// adds a sheen and the body paints nothing, so the slab shows through it.
///
/// A panel whose body is see-through — neither the root nor the content paints a fill, which is
/// how a chart host lets the GPU canvas under the scene show — keeps that body untouched. Only
/// its header takes the slab fill, and the root gets no shadow that falls outside itself: GPUI
/// paints such a shadow under the whole element, so it would darken the canvas through the
/// unfilled body.
///
/// A floating tile draws the surface itself, around the panel, so the panel inside paints
/// neither a fill nor an edge of its own.
#[derive(Clone, Debug, PartialEq)]
pub(super) struct PanelFacet {
    /// Corner radius of the panel's edge, in rendered pixels.
    pub(super) radius: f32,
    /// Fill of the panel root; `None` leaves the root unpainted.
    pub(super) root_fill: Option<Background>,
    /// Colour of the root's one-pixel edge; transparent when the host tile draws the edge.
    pub(super) edge: Hsla,
    /// Shadows of the panel root.
    pub(super) root_shadows: Vec<BoxShadow>,
    /// Background of the header; `None` leaves the header unpainted.
    pub(super) header_fill: Option<Background>,
    /// A layer painted over `header_fill`: the sheen of a header that spends its own background
    /// on the surface fill.
    pub(super) header_overlay: Option<Background>,
    /// Radius of the header's top corners, which keeps its paint inside the rounded edge.
    pub(super) header_radius: f32,
    /// Colour at the middle of the fading rule under the header.
    pub(super) header_rule: Hsla,
    /// Whether the body keeps the fill its background policy asks for.
    pub(super) body_keeps_policy_fill: bool,
}

impl PanelFacet {
    /// Resolve the faceted look of a tab panel.
    ///
    /// Args:
    ///     tokens: Active theme tokens; supply the skin, the palette and the UI scale.
    ///     placement: Where the panel sits: on its own, in a dock slot or in a floating tile.
    ///     root: Background policy of the panel root.
    ///     header: Background policy of the header.
    ///     content: Background policy of the body, as resolved for the active panel.
    ///
    /// Returns:
    ///     The faceted look, or `None` under the Flat skin, where the panel renders as it
    ///     always has.
    pub(super) fn resolve(
        tokens: &MoonThemeTokens,
        placement: PanelPlacement,
        root: MoonBackgroundPolicy,
        header: MoonBackgroundPolicy,
        content: MoonBackgroundPolicy,
    ) -> Option<Self> {
        if !tokens.skin.is_facet() {
            return None;
        }
        let p = tokens.palette;
        let floating = placement == PanelPlacement::Floating;
        let surface = facet(
            if floating {
                MoonFacetKind::Popup
            } else {
                MoonFacetKind::Slab
            },
            tokens,
        );
        let opaque = |policy| matches!(policy, MoonBackgroundPolicy::Opaque);
        // `Transparent` paints a fill of zero alpha, so it shows what lies behind exactly as
        // `NoFill` does.
        let see_through = !opaque(root) && !opaque(content);
        let sheen = linear_gradient(
            180.0,
            linear_color_stop(rgba_from(p.overlay, FACET_HEADER_SHEEN_ALPHA), 0.0),
            linear_color_stop(rgba_from(p.overlay, 0.0), 1.0),
        );
        let radius = tokens.ui(tokens.metrics.container_radius);

        let (header_fill, header_overlay) = if !see_through {
            (Some(sheen), None)
        } else if opaque(header) {
            (Some(surface.fill), Some(sheen))
        } else {
            (None, None)
        };
        let (root_fill, edge, root_shadows) = if floating {
            (None, transparent_black(), Vec::new())
        } else {
            // Only a panel on its own, with an opaque body, keeps the shadows it casts.
            let casts = placement == PanelPlacement::Standalone && !see_through;
            let shadows = surface.shadows.into_iter();
            (
                (!see_through).then_some(surface.fill),
                surface.edge,
                shadows.filter(|shadow| casts || shadow.inset).collect(),
            )
        };

        Some(Self {
            radius,
            root_fill,
            edge,
            root_shadows,
            header_fill,
            header_overlay,
            // The header starts inside the root's one-pixel border, and a floating tile adds
            // its own border outside that.
            header_radius: (radius - if floating { 2.0 } else { 1.0 }).max(0.0),
            header_rule: rgba_from(p.overlay, FACET_HEADER_RULE_ALPHA),
            body_keeps_policy_fill: see_through,
        })
    }
}

/// Glyph and matching host tooltip for the dock zoom control.
///
/// One function owns both so a restore label cannot sit on the maximize glyph.
///
/// Args:
///     zoomed: Whether this panel currently fills the dock.
///     tooltips: Host-supplied control labels; fields stay `None` when unset.
///
/// Returns:
///     The restore glyph (`U+25A1`) with `zoom_out` while zoomed, otherwise the maximize glyph
///     (`U+25A3`) with `zoom_in`.
pub(super) fn zoom_control(
    zoomed: bool,
    tooltips: &DockPanelControlTooltips,
) -> (&'static str, Option<SharedString>) {
    if zoomed {
        ("\u{25A1}", tooltips.zoom_out.clone())
    } else {
        ("\u{25A3}", tooltips.zoom_in.clone())
    }
}

impl TabPanel {
    /// Build the add button when the host offers one for this strip.
    ///
    /// Args:
    ///     cx: Application context used to read the panel names and ask the host predicate.
    ///
    /// Returns:
    ///     The button, or `None` when the layout is locked or the predicate is unset or declines.
    fn add_tab_button(&self, cx: &App) -> Option<impl IntoElement + use<>> {
        let predicate = self
            .add_tab_predicate
            .as_ref()
            .filter(|_| self.layout_editable)?;
        let names: Vec<SharedString> = self
            .items
            .iter()
            .map(|panel| panel.panel_name(cx))
            .collect();
        if !predicate(&names, cx) {
            return None;
        }
        let dock_area = self.dock_area.clone();
        let debug_selector = format!("{}:add-tab", self.id);
        // The host opens its menu under the button, so the click reports where the button was
        // painted rather than where the pointer hit it; a keyboard click has no pointer at all.
        let bounds = Rc::new(Cell::new(Bounds::default()));
        Some(
            div()
                .debug_selector(move || debug_selector)
                .relative()
                .flex()
                .flex_none()
                // The press ends here: neither the header nor the dock behind it sees it.
                .occlude()
                .on_prepaint({
                    let bounds = bounds.clone();
                    move |painted, _, _| bounds.set(painted)
                })
                .child(
                    MoonButton::new(format!("{}:add-tab", self.id))
                        .icon(ADD_TAB_ICON)
                        .size(MoonButtonSize::Tier(MoonSize::Xs))
                        .variant(MoonButtonVariant::Ghost)
                        .when_some(self.panel_control_tooltips.add_tab.clone(), |b, t| {
                            b.tooltip(t)
                        })
                        .on_click(move |_, _, cx| {
                            if let Some(dock_area) =
                                dock_area.as_ref().and_then(WeakEntity::upgrade)
                            {
                                dock_area.update(cx, |dock, cx| {
                                    dock.request_add_tab_from_user(
                                        names.clone(),
                                        bounds.get().bottom_left(),
                                        cx,
                                    );
                                });
                            }
                        })
                        .render(),
                ),
        )
    }
}

impl RenderOnce for TabPanel {
    /// Render the tab group and synchronize edge-triggered panel activation notifications.
    ///
    /// An empty tab remains a drag handle but has no title to underline.
    /// Under the Flat skin the group is a bordered box with a filled header and a filled body.
    /// Under the Facet skin it is drawn as [`PanelFacet`] resolves it.
    fn render(self, window: &mut Window, cx: &mut App) -> impl IntoElement {
        let p = MoonPalette::active(cx);
        let tokens = MoonTheme::active_tokens(cx);
        let state = window.use_keyed_state(
            ElementId::from(SharedString::from(format!("{}:state", self.id))),
            cx,
            |_, _| MoonTabPanelRuntimeState {
                active_ix: self.active_ix,
                notified_active: None,
            },
        );
        if self.dock_area.is_some() && state.read(cx).active_ix != self.active_ix {
            state.update(cx, |state, _| {
                state.active_ix = self.active_ix;
                state.notified_active = None;
            });
        }
        if let Some(dock_area) = self.dock_area.as_ref().and_then(WeakEntity::upgrade) {
            dock_area.update(cx, |dock, _| {
                dock.tab_runtime_states
                    .insert(self.id.to_string(), state.downgrade());
            });
        }
        let active_ix = state
            .read(cx)
            .active_ix
            .min(self.items.len().saturating_sub(1));
        let active_panel = self.items.get(active_ix).cloned();
        let content_policy = self
            .content_background_policy
            .or_else(|| {
                active_panel
                    .as_ref()
                    .map(|panel| panel.background_policy(cx))
            })
            .unwrap_or(MoonBackgroundPolicy::Opaque);
        let parent_view = window.current_view();
        // Announce the front tab ON CHANGE, and tell the tabs behind it that they are hidden.
        //
        // Both halves are edge-triggered: `render` runs every frame, so notifying unconditionally
        // would turn a state change into a 60 Hz poll and lease every panel entity per frame. The
        // inherited dock notifies on transition too — the two docks in this crate must not disagree
        // about what `Panel::set_active` means. A panel that is hidden the whole time is told once,
        // which is what an unread indicator needs to distinguish "on screen" from "behind a tab".
        let announced = (
            active_panel.as_ref().map(|panel| panel.panel_name(cx)),
            self.items.len(),
        );
        if state.read(cx).notified_active.as_ref() != Some(&announced) {
            for (ix, panel) in self.items.iter().enumerate() {
                panel.set_active(ix == active_ix, window, cx);
            }
            state.update(cx, |state, _| {
                state.notified_active = Some(announced.clone());
            });
        }

        let mut root = div()
            .id(ElementId::from(self.id.clone()))
            .relative()
            .size_full()
            .min_w(px(0.0))
            .min_h(px(0.0))
            .flex()
            .flex_col()
            .overflow_hidden()
            .border(px(1.0))
            .border_color(rgba_from(p.border, 1.0));
        root = self.background_policy.apply(root, p.shell_high, 0.98);
        // `None` under the Flat skin: every faceted override below is skipped and the panel
        // renders exactly what the lines around them describe.
        let panel_facet = PanelFacet::resolve(
            &tokens,
            if self.floating {
                PanelPlacement::Floating
            } else if self.dock_area.is_some() {
                PanelPlacement::Docked
            } else {
                PanelPlacement::Standalone
            },
            self.background_policy,
            self.header_background_policy,
            content_policy,
        );
        if let Some(panel_facet) = &panel_facet {
            root = root
                .rounded(px(panel_facet.radius))
                .border_color(panel_facet.edge)
                .shadow(panel_facet.root_shadows.clone());
            if let Some(fill) = panel_facet.root_fill {
                root = root.bg(fill);
            }
        }

        if self.show_header {
            let mut header = div()
                .id(ElementId::from(SharedString::from(format!(
                    "{}:header",
                    self.id
                ))))
                .h(px(tab_header_height(&tokens)))
                .flex()
                .flex_none()
                .items_center()
                .gap(px(tokens.ui(4.0)))
                .px(px(tokens.ui(6.0)))
                .border_b(px(1.0))
                .border_color(rgba_from(p.border, 1.0));
            header = self.header_background_policy.apply(header, p.panel, 1.0);
            if let Some(panel_facet) = &panel_facet {
                // The bottom border keeps its pixel of height, so the tabs sit where they do
                // under the Flat skin; it only stops painting, and the fading rule takes the row
                // it occupied. An absolute child is placed inside its parent's border, hence the
                // negative inset.
                let header_radius = px(panel_facet.header_radius);
                header = header
                    .border_color(transparent_black())
                    .rounded_t(header_radius);
                if let Some(fill) = panel_facet.header_fill {
                    header = header.bg(fill);
                }
                // Both layers go in ahead of the tabs, so a tab's hover fill and the active
                // underline paint over them.
                if let Some(overlay) = panel_facet.header_overlay {
                    header = header.child(
                        div()
                            .absolute()
                            .top_0()
                            .right_0()
                            .bottom_0()
                            .left_0()
                            .rounded_t(header_radius)
                            .bg(overlay),
                    );
                }
                header = header.child(
                    div()
                        .absolute()
                        .left_0()
                        .right_0()
                        .bottom(px(-1.0))
                        .h(px(1.0))
                        .child(fading_rule_h(panel_facet.header_rule)),
                );
            }

            let tabs_scroll_handle = window
                .use_keyed_state(
                    ElementId::from(SharedString::from(format!("{}:tabs-scroll", self.id))),
                    cx,
                    |_, _| ScrollHandle::default(),
                )
                .read(cx)
                .clone();
            let prev_tab_ix = window.use_keyed_state(
                ElementId::from(SharedString::from(format!("{}:tabs-selected", self.id))),
                cx,
                |_, _| None::<usize>,
            );
            if prev_tab_ix.read(cx).as_ref() != Some(&active_ix) {
                tabs_scroll_handle.scroll_to_item(active_ix);
                prev_tab_ix.update(cx, |value, _| *value = Some(active_ix));
            }
            let mut tabs_inner = h_flex()
                .id(ElementId::from(SharedString::from(format!(
                    "{}:tabs-inner",
                    self.id
                ))))
                .relative()
                .gap(px(tokens.ui(4.0)))
                .overflow_x_scroll()
                .track_scroll(&tabs_scroll_handle);
            let mut overflow_items: Vec<MoonMenuItem> = Vec::new();

            for (ix, panel) in self.items.iter().enumerate() {
                let selected = ix == active_ix;
                let state = state.clone();
                let dock_area = self.dock_area.clone();
                let dock_root = self.dock_root;
                let dock_path = self.dock_path.clone();
                let panel_name = panel.panel_name(cx);
                let tab_label = panel.tab_name(cx).unwrap_or_else(|| panel.panel_name(cx));
                {
                    let state = state.clone();
                    let dock_area = self.dock_area.clone();
                    let dock_root = self.dock_root;
                    let dock_path = self.dock_path.clone();
                    overflow_items.push(
                        MoonMenuItem::with_key(
                            format!("{}:overflow:{ix}", self.id),
                            panel
                                .overflow_label(cx)
                                .unwrap_or_else(|| panel_name.clone()),
                        )
                        .checked(selected)
                        .selected(selected)
                        .on_click(move |_, _, cx| {
                            state.update(cx, |state, _| state.active_ix = ix);
                            if let (Some(dock_area), Some(root)) = (dock_area.as_ref(), dock_root) {
                                _ = dock_area.update(cx, |dock, cx| {
                                    dock.activate_tab_from_user(root, &dock_path, ix, cx);
                                });
                            }
                            cx.notify(parent_view);
                        }),
                    );
                }
                let pinned = self
                    .pinned_leading_panels
                    .iter()
                    .any(|name| name.as_ref() == panel_name.as_ref());
                let tab_debug_selector = format!("{}:tab-host:{ix}", self.id);
                // The panel's own element right of the label (an unread badge, a status dot). The
                // inherited dock already renders `title_suffix` in its tab bar; the Moon dock did
                // not, so a Moon-hosted panel had no way to put anything on its tab.
                //
                // Asked of the BACKGROUND tabs only. A suffix announces what the user is not
                // looking at, and the dock is where "not looking at it" is already known — leaving
                // it to each panel would make every one of them mirror this flag to answer a
                // question its caller had in hand.
                let tab_suffix = (!selected)
                    .then(|| panel.title_suffix(window, cx))
                    .flatten();
                let show_underline = selected && !tab_label.is_empty();
                // Match the top MoonTabStrip: a mono tab with an amber bottom underline instead of
                // a panel-colored active background, its height enforced by construction through
                // MoonTabStrip::strip_height rather than a hand-copied expression. Drag, drop, and
                // double-click all share this host so docking behavior stays independent of its
                // presentation.
                let mut tab_host = div()
                    .id(ElementId::from(SharedString::from(format!(
                        "{}:tab-host:{ix}",
                        self.id
                    ))))
                    .debug_selector(move || tab_debug_selector)
                    .relative()
                    .h(px(MoonTabStrip::strip_height(&tokens)))
                    .flex()
                    .flex_none()
                    .items_center()
                    .px(px(tokens.ui(8.0)))
                    .cursor_pointer()
                    .when(!selected, |this| {
                        this.hover(move |h| h.bg(rgba_from(p.overlay, 0.018)))
                            .active(move |a| a.bg(rgba_from(p.overlay, 0.012)))
                    })
                    .child(
                        div().mt(px(tokens.ui(2.0))).child(
                            MoonText::new(tab_label)
                                .color(if selected { p.text } else { p.text_muted })
                                .font_size(10.0)
                                .line_height(13.0)
                                .weight(if selected { 600.0 } else { 400.0 })
                                .mono(true)
                                .render(),
                        ),
                    )
                    .children(tab_suffix.map(|suffix| {
                        div()
                            .mt(px(tokens.ui(2.0)))
                            .ml(px(tokens.ui(5.0)))
                            .flex()
                            .flex_none()
                            .items_center()
                            .child(suffix)
                    }))
                    .on_click(move |_, _, cx| {
                        state.update(cx, |state, _| state.active_ix = ix);
                        if let (Some(dock_area), Some(root)) = (dock_area.as_ref(), dock_root) {
                            _ = dock_area.update(cx, |dock, cx| {
                                dock.activate_tab_from_user(root, &dock_path, ix, cx);
                            });
                        }
                        cx.notify(parent_view);
                    })
                    // Right-click hands the tab to the host, which owns whatever menu a tab
                    // offers. Propagation stops here so the click cannot also reach a
                    // window-level handler behind the header.
                    .on_mouse_down(MouseButton::Right, {
                        let dock_area = self.dock_area.clone();
                        let panel_name = panel_name.clone();
                        move |event: &MouseDownEvent, _window, cx| {
                            if let Some(dock_area) =
                                dock_area.as_ref().and_then(|area| area.upgrade())
                            {
                                dock_area.update(cx, |_dock, cx| {
                                    cx.emit(DockEvent::TabContextMenu {
                                        panel_name: panel_name.clone(),
                                        position: event.position,
                                    });
                                });
                            }
                            // Consumed either way: the tab owns right-click, so a teardown-time
                            // click with the dock already gone must not fall through to whatever
                            // sits behind the header.
                            cx.stop_propagation();
                        }
                    });
                if show_underline {
                    // Reuse the exact palette-backed underline from the top tab strip.
                    tab_host = tab_host.child(crate::moon::tab::moon_active_tab_underline_scaled(
                        p,
                        tokens.clone(),
                    ));
                }
                let interactions =
                    tab_interaction_policy(self.layout_editable, pinned, self.detach_allowed);
                if interactions.accepts_drop {
                    if let (Some(dock_area), Some(root)) = (self.dock_area.clone(), self.dock_root)
                    {
                        if let Some(dock_entity) = dock_area.upgrade() {
                            let dock_id = dock_entity.entity_id();
                            let drop_dock_area = dock_area.clone();
                            let drop_path = self.dock_path.clone();
                            tab_host = tab_host
                                .drag_over::<DockTabDrag>(|style, _, _, cx| {
                                    let p = MoonPalette::active(cx);
                                    style
                                        .border_l(px(2.0))
                                        .border_color(rgba_from(p.accent, 0.9))
                                })
                                .on_drop(move |drag: &DockTabDrag, _window, cx| {
                                    if drag.dock_id != dock_id {
                                        return;
                                    }
                                    _ = drop_dock_area.update(cx, |dock, cx| {
                                        _ = if drag.root == root && drag.path == drop_path {
                                            dock.move_tab_before_from_user(
                                                root,
                                                &drop_path,
                                                drag.panel_name.as_ref(),
                                                ix,
                                                cx,
                                            )
                                        } else {
                                            dock.move_panel_to_tabs_from_user(
                                                drag.panel_name.as_ref(),
                                                root,
                                                &drop_path,
                                                ix,
                                                cx,
                                            )
                                        };
                                    });
                                });
                            if interactions.draggable {
                                let drag = DockTabDrag {
                                    dock_id,
                                    root,
                                    path: self.dock_path.clone(),
                                    panel_name: panel_name.clone(),
                                    splittable: panel.show_dock_header(cx),
                                };
                                tab_host = tab_host.on_drag(drag, |drag, _, _, cx| {
                                    cx.stop_propagation();
                                    cx.new(|_| drag.clone())
                                });
                            }
                            if interactions.detachable {
                                tab_host = tab_host.on_double_click({
                                    let dbl_area = dock_area.clone();
                                    let dbl_name = panel_name.clone();
                                    move |_, _, cx| {
                                        // A tab double-click requests the same detach action as
                                        // the header button; the host owns the detached window.
                                        if let Some(area) = dbl_area.upgrade() {
                                            area.update(cx, |dock, cx| {
                                                dock.request_detach_from_user(dbl_name.clone(), cx);
                                            });
                                        }
                                    }
                                });
                            }
                        }
                    }
                }
                tabs_inner = tabs_inner.child(tab_host);
            }

            let tabs_debug_selector = format!("{}:tabs", self.id);
            let tabs = h_flex()
                .id(ElementId::from(SharedString::from(format!(
                    "{}:tabs",
                    self.id
                ))))
                .debug_selector(move || tabs_debug_selector)
                .min_w_0()
                .overflow_x_hidden()
                .child(tabs_inner);
            header = match self.add_tab_button(cx) {
                // The tabs take their own width and give it up first, so the button follows the
                // last tab while they fit and stands still once they scroll. Its cell takes the
                // leftover space and never shrinks below the button, which keeps the button off
                // the chevron in a header too narrow for its controls.
                Some(add_tab) => header
                    .child(tabs.flex_initial())
                    .child(div().flex().flex_grow_1().flex_shrink_0().child(add_tab)),
                None => header.child(tabs.flex_1()),
            };
            let overflow_debug_selector = format!("{}:overflow-host", self.id);
            header = header.child(
                div()
                    .debug_selector(move || overflow_debug_selector)
                    .flex_none()
                    .child(
                        MoonDropdown::new(format!("{}:overflow", self.id))
                            .trigger_icon(MOON_ICON_CARET_DOWN)
                            .trigger_caret(false)
                            .trigger_variant(MoonButtonVariant::Ghost)
                            .trigger_size(MoonButtonSize::Tier(MoonSize::Xs))
                            .when_some(
                                self.panel_control_tooltips.overflow.clone(),
                                |this, tooltip| this.trigger_tooltip(tooltip),
                            )
                            .items(overflow_items),
                    ),
            );
            // Leftover space lives before the chevron, in the tabs or in the add button's cell; a
            // second growing sibling here would steal half the header. Toolbar buttons stay `flex_none` after
            // the chevron.
            if let Some(panel) = active_panel.as_ref() {
                let mut tools = h_flex().flex_none().items_center().gap(px(tokens.ui(4.0)));
                if let Some(buttons) = panel.toolbar_buttons(window, cx) {
                    for button in buttons {
                        tools = tools.child(button);
                    }
                }
                if self.show_panel_controls {
                    let panel_name = panel.panel_name(cx);
                    // Same membership the tab loop feeds `tab_interaction_policy`, so a pinned
                    // tab cannot be undraggable and still show a dead close control.
                    let pinned = self
                        .pinned_leading_panels
                        .iter()
                        .any(|name| name.as_ref() == panel_name.as_ref());
                    if self.layout_editable && self.detach_allowed && panel.detachable(cx) {
                        let dock_area = self.dock_area.clone();
                        tools = tools.child(
                            MoonButton::new(format!("{}:detach", self.id))
                                .label("⧉")
                                .size(MoonButtonSize::Tier(MoonSize::Xs))
                                .variant(MoonButtonVariant::Ghost)
                                .when_some(self.panel_control_tooltips.detach.clone(), |b, t| {
                                    b.tooltip(t)
                                })
                                .on_click({
                                    let panel_name = panel_name.clone();
                                    move |_, _, cx| {
                                        if let Some(dock_area) =
                                            dock_area.as_ref().and_then(|area| area.upgrade())
                                        {
                                            dock_area.update(cx, |dock, cx| {
                                                dock.request_detach_from_user(
                                                    panel_name.clone(),
                                                    cx,
                                                );
                                            });
                                        }
                                    }
                                })
                                .render(),
                        );
                    }
                    if panel.zoomable(cx) {
                        let dock_area = self.dock_area.clone();
                        let zoomed = self
                            .dock_area
                            .as_ref()
                            .and_then(|dock_area| dock_area.upgrade())
                            .and_then(|dock_area| dock_area.read(cx).zoomed_panel.as_ref().cloned())
                            .as_ref()
                            == Some(&panel_name);
                        let (zoom_label, zoom_tooltip) =
                            zoom_control(zoomed, &self.panel_control_tooltips);
                        tools = tools.child(
                            MoonButton::new(format!("{}:zoom", self.id))
                                .label(zoom_label)
                                .size(MoonButtonSize::Tier(MoonSize::Xs))
                                .variant(MoonButtonVariant::Ghost)
                                .when_some(zoom_tooltip, |b, t| b.tooltip(t))
                                .on_click({
                                    let panel_name = panel_name.clone();
                                    move |_, window, cx| {
                                        if let Some(dock_area) =
                                            dock_area.as_ref().and_then(|area| area.upgrade())
                                        {
                                            dock_area.update(cx, |dock, cx| {
                                                dock.toggle_zoom_panel(
                                                    panel_name.clone(),
                                                    window,
                                                    cx,
                                                );
                                            });
                                        }
                                    }
                                })
                                .render(),
                        );
                    }
                    if close_control_shown(
                        self.layout_editable,
                        self.close_allowed,
                        panel.closable(cx),
                        pinned,
                    ) {
                        let dock_area = self.dock_area.clone();
                        tools = tools.child(
                            MoonButton::new(format!("{}:close", self.id))
                                .label("×")
                                .size(MoonButtonSize::Tier(MoonSize::Xs))
                                .variant(MoonButtonVariant::Ghost)
                                .when_some(self.panel_control_tooltips.close.clone(), |b, t| {
                                    b.tooltip(t)
                                })
                                .on_click({
                                    let panel_name = panel_name.clone();
                                    move |_, _window, cx| {
                                        if let Some(dock_area) =
                                            dock_area.as_ref().and_then(|area| area.upgrade())
                                        {
                                            // The host decides whether close returns the panel to
                                            // its home strip or destroys it; the dock only asks.
                                            dock_area.update(cx, |dock, cx| {
                                                dock.request_close_from_user(
                                                    panel_name.clone(),
                                                    cx,
                                                );
                                            });
                                        }
                                    }
                                })
                                .render(),
                        );
                    }
                }
                header = header.child(tools);
            }

            root = root.child(header);
        }

        let mut content = div()
            .id(ElementId::from(SharedString::from(format!(
                "{}:content",
                self.id
            ))))
            .relative()
            .flex_1()
            .w_full()
            .min_h(px(0.0))
            .overflow_hidden();
        // A faceted slab shows through its body, so the body drops its own fill there. A
        // see-through body is left to its policy, which paints nothing over the canvas behind.
        let body_keeps_policy_fill = panel_facet
            .as_ref()
            .is_none_or(|panel_facet| panel_facet.body_keeps_policy_fill);
        if body_keeps_policy_fill {
            content = content_policy.apply(content, p.shell, 1.0);
        }

        if let Some(panel) = active_panel {
            let mut panel_host = div().absolute().top_0().right_0().bottom_0().left_0();
            if body_keeps_policy_fill {
                panel_host = content_policy.apply(panel_host, p.shell, 1.0);
            }
            content = content.child(panel_host.child(panel.render_panel(window, cx)));
        }

        root.child(content)
    }
}
