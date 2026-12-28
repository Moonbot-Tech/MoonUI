use std::{cell::RefCell, rc::Rc, time::Duration};

use gpui::{
    Action, AnyElement, AnyView, App, AppContext, Bounds, Context, Display, Element, ElementId,
    GlobalElementId, Half, InspectorElementId, IntoElement, LayoutId, MouseButton, ParentElement,
    Pixels, Point, Position, Render, SharedString, Size, StatefulInteractiveElement, Style,
    StyleRefinement, Styled, Task, Window, deferred, div, point, prelude::FluentBuilder, px,
};

use crate::{
    ActiveTheme, StyledExt,
    animation::{Transition, ease_in_out_cubic, ease_out_cubic},
    h_flex,
    kbd::Kbd,
    layer::LAYER_TOOLTIP,
    moon::{MoonThemeScope, ThemeOverride},
    root::Root,
    text::Text,
};

pub(crate) fn init(_cx: &mut App) {
    // No app-level init needed — TooltipOverlay is per-window via Root.
}

// ── Tooltip view (unchanged API) ────────────────────────────────────────────

enum TooltipContext {
    Text(Text),
    Element(Box<dyn Fn(&mut Window, &mut App) -> AnyElement>),
}

/// A Tooltip element that can display text or custom content,
/// with optional key binding information.
pub struct Tooltip {
    style: StyleRefinement,
    content: TooltipContext,
    key_binding: Option<Kbd>,
    action: Option<(Box<dyn Action>, Option<SharedString>)>,
}

impl Tooltip {
    /// Create a Tooltip with a text content.
    pub fn new(text: impl Into<Text>) -> Self {
        Self {
            style: StyleRefinement::default(),
            content: TooltipContext::Text(text.into()),
            key_binding: None,
            action: None,
        }
    }

    /// Create a Tooltip with a custom element.
    pub fn element<E, F>(builder: F) -> Self
    where
        E: IntoElement,
        F: Fn(&mut Window, &mut App) -> E + 'static,
    {
        Self {
            style: StyleRefinement::default(),
            key_binding: None,
            action: None,
            content: TooltipContext::Element(Box::new(move |window, cx| {
                builder(window, cx).into_any_element()
            })),
        }
    }

    /// Set Action to display key binding information for the tooltip if it exists.
    pub fn action(mut self, action: &dyn Action, context: Option<&str>) -> Self {
        self.action = Some((action.boxed_clone(), context.map(SharedString::new)));
        self
    }

    /// Set KeyBinding information for the tooltip.
    pub fn key_binding(mut self, key_binding: Option<Kbd>) -> Self {
        self.key_binding = key_binding;
        self
    }

    /// Build the tooltip and return it as an `AnyView`.
    pub fn build(self, _: &mut Window, cx: &mut App) -> AnyView {
        cx.new(|_| self).into()
    }
}

impl FluentBuilder for Tooltip {}
impl Styled for Tooltip {
    fn style(&mut self) -> &mut StyleRefinement {
        &mut self.style
    }
}
impl Render for Tooltip {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let key_binding = if let Some(key_binding) = &self.key_binding {
            Some(key_binding.clone())
        } else {
            if let Some((action, context)) = &self.action {
                Kbd::binding_for_action(
                    action.as_ref(),
                    context.as_ref().map(|s| s.as_ref()),
                    window,
                )
            } else {
                None
            }
        };

        div().child(
            // Wrap in a child, to ensure the left margin is applied to the tooltip
            h_flex()
                .font_family(cx.theme().font_family.clone())
                .m_3()
                .bg(cx.theme().popover)
                .text_color(cx.theme().popover_foreground)
                .bg(cx.theme().popover)
                .border_1()
                .border_color(cx.theme().border)
                .shadow_md()
                .rounded(px(6.))
                .justify_between()
                .py_0p5()
                .px_2()
                .text_sm()
                .gap_3()
                .refine_style(&self.style)
                .map(|this| {
                    this.child(div().map(|this| match self.content {
                        TooltipContext::Text(ref text) => this.child(text.clone()),
                        TooltipContext::Element(ref builder) => this.child(builder(window, cx)),
                    }))
                })
                .when_some(key_binding, |this, kbd| {
                    this.child(
                        div()
                            .text_xs()
                            .flex_shrink_0()
                            .text_color(cx.theme().muted_foreground)
                            .child(kbd.appearance(false)),
                    )
                }),
        )
    }
}

// ── Managed tooltip system ──────────────────────────────────────────────────

/// Grace period: if a tooltip was hidden within this time, skip delay for next show.
const GRACE_PERIOD: Duration = Duration::from_millis(300);
/// Delay before showing a tooltip when no tooltip is currently active.
const SHOW_DELAY: Duration = Duration::from_millis(500);
/// Duration of the slide-down enter animation.
const ENTER_DURATION: Duration = Duration::from_millis(150);
/// Duration of the position-slide animation when switching tooltips.
const SLIDE_DURATION: Duration = Duration::from_millis(200);
const TOOLTIP_WINDOW_MARGIN: Pixels = px(4.);

#[derive(Clone, Copy, Debug, PartialEq)]
enum TooltipPlacement {
    Above,
    Below,
}

#[derive(Clone, Copy, Debug, PartialEq)]
struct TooltipOverlayPosition {
    bounds: Bounds<Pixels>,
    placement: TooltipPlacement,
}

fn tooltip_overlay_position(
    trigger_bounds: Bounds<Pixels>,
    tooltip_size: Size<Pixels>,
    viewport_size: Size<Pixels>,
    margin: Pixels,
) -> TooltipOverlayPosition {
    let centered_x = trigger_bounds.center().x - tooltip_size.width.half();
    let above_bounds = Bounds::new(
        point(centered_x, trigger_bounds.top() - tooltip_size.height),
        tooltip_size,
    );
    let below_bounds = Bounds::new(point(centered_x, trigger_bounds.bottom()), tooltip_size);

    let bottom_limit = (viewport_size.height - margin).max(margin);
    let available_above = (trigger_bounds.top() - margin).max(px(0.));
    let available_below = (bottom_limit - trigger_bounds.bottom()).max(px(0.));

    let (bounds, placement) = if above_bounds.top() >= margin {
        (above_bounds, TooltipPlacement::Above)
    } else if below_bounds.bottom() <= bottom_limit {
        (below_bounds, TooltipPlacement::Below)
    } else if available_below >= available_above {
        (below_bounds, TooltipPlacement::Below)
    } else {
        (above_bounds, TooltipPlacement::Above)
    };

    TooltipOverlayPosition {
        bounds: clamp_tooltip_bounds(bounds, viewport_size, margin),
        placement,
    }
}

fn clamp_tooltip_bounds(
    mut bounds: Bounds<Pixels>,
    viewport_size: Size<Pixels>,
    margin: Pixels,
) -> Bounds<Pixels> {
    let right_limit = (viewport_size.width - margin).max(margin);
    let bottom_limit = (viewport_size.height - margin).max(margin);

    if bounds.right() > right_limit {
        bounds.origin.x -= bounds.right() - right_limit;
    }
    if bounds.left() < margin {
        bounds.origin.x = margin;
    }

    if bounds.bottom() > bottom_limit {
        bounds.origin.y -= bounds.bottom() - bottom_limit;
    }
    if bounds.top() < margin {
        bounds.origin.y = margin;
    }

    bounds
}

struct TooltipOverlayPositioner {
    trigger_bounds: Bounds<Pixels>,
    children: Vec<AnyElement>,
}

struct TooltipOverlayPositionerState {
    child_layout_ids: Vec<LayoutId>,
}

fn tooltip_overlay_positioner(trigger_bounds: Bounds<Pixels>) -> TooltipOverlayPositioner {
    TooltipOverlayPositioner {
        trigger_bounds,
        children: Vec::new(),
    }
}

impl ParentElement for TooltipOverlayPositioner {
    fn extend(&mut self, elements: impl IntoIterator<Item = AnyElement>) {
        self.children.extend(elements);
    }
}

impl Element for TooltipOverlayPositioner {
    type RequestLayoutState = TooltipOverlayPositionerState;
    type PrepaintState = ();

    fn id(&self) -> Option<ElementId> {
        None
    }

    fn source_location(&self) -> Option<&'static core::panic::Location<'static>> {
        None
    }

    fn request_layout(
        &mut self,
        _id: Option<&GlobalElementId>,
        _inspector_id: Option<&InspectorElementId>,
        window: &mut Window,
        cx: &mut App,
    ) -> (LayoutId, Self::RequestLayoutState) {
        let child_layout_ids = self
            .children
            .iter_mut()
            .map(|child| child.request_layout(window, cx))
            .collect::<Vec<_>>();

        let layout_id = window.request_layout(
            Style {
                position: Position::Absolute,
                display: Display::Flex,
                ..Style::default()
            },
            child_layout_ids.iter().copied(),
            cx,
        );

        (
            layout_id,
            TooltipOverlayPositionerState { child_layout_ids },
        )
    }

    fn prepaint(
        &mut self,
        _id: Option<&GlobalElementId>,
        _inspector_id: Option<&InspectorElementId>,
        bounds: Bounds<Pixels>,
        request_layout: &mut Self::RequestLayoutState,
        window: &mut Window,
        cx: &mut App,
    ) {
        if request_layout.child_layout_ids.is_empty() {
            return;
        }

        let mut child_min: Point<Pixels> = point(Pixels::MAX, Pixels::MAX);
        let mut child_max = Point::default();
        for child_layout_id in &request_layout.child_layout_ids {
            let child_bounds = window.layout_bounds(*child_layout_id);
            child_min = child_min.min(&child_bounds.origin);
            child_max = child_max.max(&child_bounds.bottom_right());
        }

        let tooltip_size: Size<Pixels> = (child_max - child_min).into();
        let client_inset = window.client_inset().unwrap_or(px(0.));
        let tooltip_position = tooltip_overlay_position(
            self.trigger_bounds,
            tooltip_size,
            window.viewport_size(),
            TOOLTIP_WINDOW_MARGIN + client_inset,
        );

        let offset = tooltip_position.bounds.origin - bounds.origin;
        let offset = point(offset.x.round(), offset.y.round());

        window.with_element_offset(offset, |window| {
            for child in &mut self.children {
                child.prepaint(window, cx);
            }
        });
    }

    fn paint(
        &mut self,
        _id: Option<&GlobalElementId>,
        _inspector_id: Option<&InspectorElementId>,
        _bounds: Bounds<Pixels>,
        _request_layout: &mut Self::RequestLayoutState,
        _prepaint: &mut Self::PrepaintState,
        window: &mut Window,
        cx: &mut App,
    ) {
        for child in &mut self.children {
            child.paint(window, cx);
        }
    }
}

impl IntoElement for TooltipOverlayPositioner {
    type Element = Self;

    fn into_element(self) -> Self::Element {
        self
    }
}

/// A pending hover and the newly rendered trigger share the same scope cell.
type TooltipScope = Rc<RefCell<TriggerTheme>>;

/// Publication happens after overlay layout and may run more than once in a draw.
pub(crate) struct TriggerTheme {
    current: Rc<ThemeOverride>,
    painted: Option<Rc<ThemeOverride>>,
    pending: bool,
    hover_epoch: Option<usize>,
}

/// Content for a managed tooltip.
#[derive(Clone)]
pub(crate) struct TooltipContent {
    pub build: Rc<dyn Fn(&mut Window, &mut App) -> AnyView>,
    pub trigger_bounds: Bounds<Pixels>,
    pub theme_scope: Option<TooltipScope>,
}

/// A managed hover belongs to the host, independent of its private scope cache.
struct TooltipHover {
    owner: GlobalElementId,
    content: TooltipContent,
}

impl TooltipHover {
    /// Show this trigger's tooltip on entry. On leave, only its own pending or visible
    /// tooltip may be hidden, since a sibling may already have entered in the same window.
    fn hover(&self, hovered: bool, window: &mut Window, cx: &mut App) {
        let Some(overlay) = Root::tooltip_overlay(window, cx) else {
            return;
        };
        overlay.update(cx, |overlay, cx| {
            if hovered {
                overlay.request_show(self.content.clone(), window, cx);
                overlay.hover_owner = Some(self.owner.clone());
                if let Some(cell) = &self.content.theme_scope {
                    cell.borrow_mut().hover_epoch = Some(overlay.epoch);
                }
            } else if self.content.theme_scope.as_ref().map_or_else(
                || overlay.hover_owner.as_ref() == Some(&self.owner),
                |cell| cell.borrow_mut().hover_epoch.take() == Some(overlay.epoch),
            ) {
                overlay.request_hide(window, cx);
            }
        });
    }
}

/// Manages tooltip lifecycle: delay, grace period, animations, and rendering.
///
/// A single instance lives in [`Root`] per window. Components register hover
/// via [`ManagedTooltipExt::managed_tooltip`] which calls into this overlay.
pub struct TooltipOverlay {
    content: Option<TooltipContent>,
    /// The host path of the active hover, including the delay before content exists.
    hover_owner: Option<GlobalElementId>,
    prev_trigger_bounds: Option<Bounds<Pixels>>,
    epoch: usize,
    had_recent_tooltip: bool,
    animation_epoch: usize,
    is_switching: bool,

    _show_task: Option<Task<()>>,
    _hide_task: Option<Task<()>>,
}

impl TooltipOverlay {
    /// Create an idle overlay with no pending hover or animation.
    pub fn new() -> Self {
        Self {
            content: None,
            hover_owner: None,
            prev_trigger_bounds: None,
            epoch: 0,
            had_recent_tooltip: false,
            animation_epoch: 0,
            is_switching: false,
            _show_task: None,
            _hide_task: None,
        }
    }

    /// Only the currently visible trigger can request an overlay redraw.
    fn shows_scope(&self, cell: &TooltipScope) -> bool {
        self.content
            .as_ref()
            .and_then(|c| c.theme_scope.as_ref())
            .is_some_and(|shown| Rc::ptr_eq(shown, cell))
    }

    fn next_epoch(&mut self) -> usize {
        self.epoch += 1;
        self.epoch
    }

    /// Request showing a tooltip. If another tooltip is active or was recently
    /// hidden, shows immediately with a slide animation. Otherwise starts a delay.
    pub(crate) fn request_show(
        &mut self,
        content: TooltipContent,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        // Cancel any pending hide
        self._hide_task = None;
        // Direct overlay requests have no host. Managed hovers attach theirs on return.
        self.hover_owner = None;
        let epoch = self.next_epoch();

        let was_visible = self.content.is_some();
        let in_grace = self.had_recent_tooltip;

        if was_visible || in_grace {
            // Switch: show immediately with slide animation
            self.prev_trigger_bounds = self.content.as_ref().map(|c| c.trigger_bounds);
            self.content = Some(content);
            self._show_task = None;
            self.is_switching = was_visible;
            self.animation_epoch += 1;
            cx.notify();
        } else {
            // New: delay then show with slideDown
            let content = content.clone();
            self._show_task = Some(cx.spawn_in(window, async move |this, cx| {
                cx.background_executor().timer(SHOW_DELAY).await;
                let _ = this.update_in(cx, |this, _, cx| {
                    if this.epoch != epoch {
                        return;
                    }

                    this.content = Some(content);
                    this.prev_trigger_bounds = None;
                    this.is_switching = false;
                    this.animation_epoch += 1;
                    cx.notify();
                });
            }));
        }
    }

    /// Request hiding the current tooltip. Starts a brief grace period so that
    /// moving to another tooltip-bearing element feels instant.
    pub(crate) fn request_hide(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        // Cancel any pending show
        self._show_task = None;
        self.hover_owner = None;

        if self.content.is_none() {
            return;
        }

        let epoch = self.next_epoch();
        self.had_recent_tooltip = true;

        self._hide_task = Some(cx.spawn_in(window, async move |this, cx| {
            cx.background_executor().timer(GRACE_PERIOD).await;
            let _ = this.update_in(cx, |this, _, cx| {
                if this.epoch != epoch {
                    return;
                }
                this.content = None;
                this.prev_trigger_bounds = None;
                this.had_recent_tooltip = false;
                cx.notify();
            });
        }));
    }

    pub(crate) fn hide(&mut self, cx: &mut Context<Self>) {
        if self.clear_state() {
            cx.notify();
        }
    }

    /// Forget the running hover and all timers. Return whether the overlay needs a redraw.
    fn clear_state(&mut self) -> bool {
        let changed = self.content.is_some()
            || self.prev_trigger_bounds.is_some()
            || self.had_recent_tooltip
            || self.is_switching
            || self._show_task.is_some()
            || self._hide_task.is_some();

        self.content = None;
        self.hover_owner = None;
        self.prev_trigger_bounds = None;
        self.had_recent_tooltip = false;
        self.is_switching = false;
        self._show_task = None;
        self._hide_task = None;

        changed
    }
}

impl Render for TooltipOverlay {
    /// Resolve the trigger's latest scope at display time, after the hover delay.
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let Some(content) = self.content.as_ref() else {
            return div().into_any_element();
        };

        let content_view = if let Some(cell) = &content.theme_scope {
            let scope = cell.borrow().current.clone();
            cell.borrow_mut().painted = Some(scope.clone());
            MoonThemeScope::build_overlay(scope, window, cx, |window, cx| {
                (content.build)(window, cx)
            })
            .into_any_element()
        } else {
            (content.build)(window, cx).into_any_element()
        };
        let trigger_bounds = content.trigger_bounds;
        let animation_epoch = self.animation_epoch;
        let is_switching = self.is_switching;
        let prev_trigger_bounds = self.prev_trigger_bounds;

        // The managed tooltip overlay must outrank every other deferred band, including
        // LAYER_MOON_POPOVER, because a tooltip is the topmost transient surface. The matching
        // literal 2 in src/time/date_picker.rs:512 is deliberately left alone: that file is a
        // Mirror component with a zero donor-drift budget, and any byte change there fails
        // `cargo xtask component-mirror`. That literal is the date picker's calendar overlay, so
        // it is still subject to this bug: a MoonDatePicker inside a MoonPopover has its calendar
        // painted underneath. Fixing it needs a donor-side change or a component-class change;
        // it is a follow-up, not resolved.
        deferred(
            tooltip_overlay_positioner(trigger_bounds).child(div().child(content_view).map(|el| {
                if is_switching {
                    let Some(prev_bounds) = prev_trigger_bounds else {
                        return el.into_any_element();
                    };

                    let is_same_y =
                        (trigger_bounds.origin.y - prev_bounds.origin.y).abs() < px(10.);
                    if !is_same_y {
                        // If the new trigger is at a different Y level, don't slide horizontally
                        // to avoid weird diagonal movement. (We could consider sliding vertically
                        // in this case, but it might be less visually clear.)
                        return el.into_any_element();
                    }

                    let dx = trigger_bounds.center().x - prev_bounds.center().x;

                    Transition::new(SLIDE_DURATION)
                        .ease(ease_in_out_cubic)
                        .slide_x(-dx, px(0.))
                        .apply(
                            el,
                            ElementId::NamedInteger("tooltip-slide".into(), animation_epoch as u64),
                        )
                        .into_any_element()
                } else {
                    // New tooltip: slideDown + fadeIn
                    Transition::new(ENTER_DURATION)
                        .ease(ease_out_cubic)
                        .slide_y(px(4.), px(0.))
                        .fade(0.0, 1.0)
                        .apply(
                            el,
                            ElementId::NamedInteger("tooltip-enter".into(), animation_epoch as u64),
                        )
                        .into_any_element()
                }
            })),
        )
        .with_priority(LAYER_TOOLTIP)
        .into_any_element()
    }
}

// ── Extension trait for managed tooltips ─────────────────────────────────────

// ── Shared tooltip state for components ─────────────────────────────────────

/// Shared tooltip state that components (Button, Switch, Checkbox, Radio, etc.)
/// can embed to get `.tooltip()` support with minimal boilerplate.
#[derive(Default)]
pub(crate) struct ComponentTooltip {
    pub text: Option<(
        SharedString,
        Option<(Rc<Box<dyn Action>>, Option<SharedString>)>,
    )>,
    pub builder: Option<Rc<dyn Fn(&mut Window, &mut App) -> AnyView>>,
}

impl ComponentTooltip {
    /// Apply this tooltip to a `Stateful<Div>` (or any `ManagedTooltipExt` element).
    pub fn apply<E: ManagedTooltipExt>(self, el: E) -> E {
        if let Some(builder) = self.builder {
            el.managed_tooltip(move |window, cx| builder(window, cx))
        } else if let Some((text, action)) = self.text {
            el.managed_tooltip(move |window, cx| {
                Tooltip::new(text.clone())
                    .when_some(action.clone(), |this, (action, context)| {
                        this.action(
                            action.boxed_clone().as_ref(),
                            context.as_ref().map(|c| c.as_ref()),
                        )
                    })
                    .build(window, cx)
            })
        } else {
            el
        }
    }
}

// ── Internal managed tooltip trait ──────────────────────────────────────────

/// Compare the final publication with what was drawn, once per visible trigger per update.
fn check_tooltip_theme(cell: TooltipScope, overlay: gpui::Entity<TooltipOverlay>, cx: &mut App) {
    let mut theme = cell.borrow_mut();
    theme.pending = false;
    if let Some(painted) = &theme.painted
        && !painted.same_theme(&theme.current)
        && overlay.read(cx).shows_scope(&cell)
    {
        cx.notify(overlay.entity_id());
    }
}

/// Keep the scope key private to the tooltip so matching child ids remain independent.
fn publish_tooltip_scope(
    scope: Rc<ThemeOverride>,
    owner: &GlobalElementId,
    window: &mut Window,
    cx: &mut App,
) -> TooltipScope {
    let key = scope
        .scope_key
        .clone()
        .expect("a trigger captures only a subtree");
    window.with_global_id(key, |id, window| {
        window.with_element_state::<TooltipScope, _>(id, |previous, window| {
            let cell = previous.unwrap_or_else(|| {
                // A new scope may resize its host. Another row can occupy the old bounds.
                let hover_epoch = Root::tooltip_overlay(window, cx).and_then(|overlay| {
                    let overlay = overlay.read(cx);
                    (overlay.hover_owner.as_ref() == Some(owner)).then_some(overlay.epoch)
                });
                Rc::new(RefCell::new(TriggerTheme {
                    current: scope.clone(),
                    painted: None,
                    pending: false,
                    hover_epoch,
                }))
            });
            let mut theme = cell.borrow_mut();
            if !Rc::ptr_eq(&theme.current, &scope) {
                theme.current = scope;
                if !theme.pending
                    && theme.painted.is_some()
                    && let Some(overlay) = Root::tooltip_overlay(window, cx)
                    && overlay.read(cx).shows_scope(&cell)
                {
                    theme.pending = true;
                    let trigger = cell.clone();
                    cx.defer(move |cx| check_tooltip_theme(trigger, overlay, cx));
                }
            }
            drop(theme);
            (cell.clone(), cell)
        })
    })
}

/// One absolute measurement child. Only a scoped trigger needs its own hover target.
struct TooltipTrigger {
    build: Rc<dyn Fn(&mut Window, &mut App) -> AnyView>,
    unscoped: Rc<RefCell<Option<TooltipHover>>>,
}

impl IntoElement for TooltipTrigger {
    type Element = Self;

    /// Keep the host id path intact.
    fn into_element(self) -> Self {
        self
    }
}

impl Element for TooltipTrigger {
    type RequestLayoutState = Option<Rc<ThemeOverride>>;
    type PrepaintState = Option<(gpui::Hitbox, TooltipScope, TooltipHover)>;

    /// The measurement child has no persistent element state.
    fn id(&self) -> Option<ElementId> {
        None
    }

    /// The measurement child has no independent inspector location.
    fn source_location(&self) -> Option<&'static core::panic::Location<'static>> {
        None
    }

    /// Auto insets preserve the original unscoped anchor. Pin the scoped hitbox to
    /// the host's padding box so leading padding cannot shift it past the opposite edge.
    /// The host's border stays outside it: a pointer resting there opens no tooltip.
    fn request_layout(
        &mut self,
        _: Option<&GlobalElementId>,
        _: Option<&InspectorElementId>,
        window: &mut Window,
        cx: &mut App,
    ) -> (LayoutId, Self::RequestLayoutState) {
        let scope = ThemeOverride::current_scope(cx);
        let mut style = Style {
            position: Position::Absolute,
            size: Size::full(),
            ..Style::default()
        };
        if scope.is_some() {
            style.inset = gpui::Edges::<gpui::Length>::zero();
        }
        (window.request_layout(style, [], cx), scope)
    }

    /// Capture the same host path with or without a scope, before pushing its private key.
    fn prepaint(
        &mut self,
        _: Option<&GlobalElementId>,
        _: Option<&InspectorElementId>,
        bounds: Bounds<Pixels>,
        scope: &mut Self::RequestLayoutState,
        window: &mut Window,
        cx: &mut App,
    ) -> Self::PrepaintState {
        let mut hover = TooltipHover {
            owner: window.with_global_id("managed-tooltip".into(), |id, _| id.clone()),
            content: TooltipContent {
                build: self.build.clone(),
                trigger_bounds: bounds,
                theme_scope: None,
            },
        };
        let Some(scope) = scope.take() else {
            *self.unscoped.borrow_mut() = Some(hover);
            return None;
        };
        let cell = publish_tooltip_scope(scope, &hover.owner, window, cx);
        hover.content.theme_scope = Some(cell.clone());
        let hitbox = window.insert_hitbox(bounds, gpui::HitboxBehavior::Normal);
        Some((hitbox, cell, hover))
    }

    /// Matching child ids share the host hover bit, so scoped triggers track their own.
    fn paint(
        &mut self,
        _: Option<&GlobalElementId>,
        _: Option<&InspectorElementId>,
        _: Bounds<Pixels>,
        _: &mut Self::RequestLayoutState,
        scoped: &mut Self::PrepaintState,
        window: &mut Window,
        _: &mut App,
    ) {
        let Some((hitbox, cell, trigger)) = scoped.take() else {
            return;
        };
        window.on_mouse_event(move |event: &gpui::MouseMoveEvent, phase, window, cx| {
            if phase.bubble() {
                let hovered = event.pressed_button.is_none()
                    && !cx.has_active_drag()
                    && hitbox.is_hovered(window);
                if hovered != cell.borrow().hover_epoch.is_some() {
                    trigger.hover(hovered, window, cx);
                }
            }
        });
    }
}

pub(crate) trait ManagedTooltipExt:
    StatefulInteractiveElement + ParentElement + Sized
{
    /// Let the host track unscoped hover and the measurement child handle scoped hover.
    fn managed_tooltip(
        self,
        build_tooltip: impl Fn(&mut Window, &mut App) -> AnyView + 'static,
    ) -> Self {
        let trigger = Rc::new(RefCell::new(None));
        self.child(TooltipTrigger {
            build: Rc::new(build_tooltip),
            unscoped: trigger.clone(),
        })
        .on_hover(move |hovered, window, cx| {
            if let Some(host) = trigger.borrow().as_ref() {
                host.hover(*hovered, window, cx);
            }
        })
        .on_mouse_down(MouseButton::Left, move |_, window, cx| {
            if let Some(overlay) = Root::tooltip_overlay(window, cx) {
                overlay.update(cx, |overlay, cx| {
                    overlay.hide(cx);
                });
            }
        })
    }
}

impl<E: StatefulInteractiveElement + ParentElement> ManagedTooltipExt for E {}

#[cfg(test)]
mod tests {
    use super::*;
    use gpui::size;

    /// Build an unscoped tooltip for lifecycle tests.
    fn test_content(bounds: Bounds<Pixels>) -> TooltipContent {
        TooltipContent {
            build: Rc::new(|window, cx| Tooltip::new("Test tooltip").build(window, cx)),
            trigger_bounds: bounds,
            theme_scope: Default::default(),
        }
    }

    fn test_bounds(x: f32, y: f32, width: f32, height: f32) -> Bounds<Pixels> {
        Bounds::new(point(px(x), px(y)), size(px(width), px(height)))
    }

    fn test_size(width: f32, height: f32) -> Size<Pixels> {
        size(px(width), px(height))
    }

    #[test]
    fn tooltip_overlay_clear_state_resets_active_tooltip() {
        let mut overlay = TooltipOverlay::new();

        overlay.content = Some(test_content(test_bounds(10., 10., 40., 20.)));
        overlay.prev_trigger_bounds = Some(test_bounds(0., 0., 40., 20.));
        overlay.had_recent_tooltip = true;
        overlay.is_switching = true;
        overlay._show_task = Some(Task::ready(()));

        assert!(overlay.clear_state());
        assert!(overlay.content.is_none());
        assert!(overlay.prev_trigger_bounds.is_none());
        assert!(!overlay.had_recent_tooltip);
        assert!(!overlay.is_switching);
        assert!(overlay._show_task.is_none());
        assert!(overlay._hide_task.is_none());
    }

    #[test]
    fn tooltip_overlay_position_prefers_above_when_space_allows() {
        let trigger_bounds = test_bounds(100., 80., 80., 24.);
        let position = tooltip_overlay_position(
            trigger_bounds,
            test_size(120., 30.),
            test_size(300., 200.),
            TOOLTIP_WINDOW_MARGIN,
        );

        assert_eq!(position.placement, TooltipPlacement::Above);
        assert_eq!(position.bounds.origin.x, px(80.));
        assert_eq!(position.bounds.origin.y, px(50.));
        assert_eq!(position.bounds.bottom(), trigger_bounds.top());
    }

    #[test]
    fn tooltip_overlay_position_flips_below_near_top_edge() {
        let trigger_bounds = test_bounds(24., 4., 120., 32.);
        let position = tooltip_overlay_position(
            trigger_bounds,
            test_size(240., 32.),
            test_size(520., 260.),
            TOOLTIP_WINDOW_MARGIN,
        );

        assert_eq!(position.placement, TooltipPlacement::Below);
        assert_eq!(position.bounds.top(), trigger_bounds.bottom());
        assert!(position.bounds.top() >= trigger_bounds.bottom());
    }

    #[test]
    fn tooltip_overlay_position_clamps_horizontal_edges() {
        let trigger_bounds = test_bounds(4., 80., 24., 24.);
        let position = tooltip_overlay_position(
            trigger_bounds,
            test_size(120., 30.),
            test_size(300., 200.),
            TOOLTIP_WINDOW_MARGIN,
        );

        assert_eq!(position.placement, TooltipPlacement::Above);
        assert_eq!(position.bounds.left(), TOOLTIP_WINDOW_MARGIN);
    }

    #[test]
    fn tooltip_overlay_position_uses_larger_side_when_neither_side_fits() {
        let trigger_bounds = test_bounds(120., 20., 40., 20.);
        let position = tooltip_overlay_position(
            trigger_bounds,
            test_size(160., 120.),
            test_size(300., 100.),
            TOOLTIP_WINDOW_MARGIN,
        );

        assert_eq!(position.placement, TooltipPlacement::Below);
        assert_eq!(position.bounds.top(), TOOLTIP_WINDOW_MARGIN);
        assert_eq!(position.bounds.left(), px(60.));
    }
}
