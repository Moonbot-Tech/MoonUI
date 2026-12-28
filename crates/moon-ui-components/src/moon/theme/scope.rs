//! Per-window themes and temporary overrides for a subtree and its captured overlays.

use super::{BaseTheme, MoonTheme, MoonThemeConfig};
use crate::StyledExt as _;
use gpui::{
    AnyElement, App, AppContext as _, Bounds, Element, ElementId, Global, GlobalElementId,
    InspectorElementId, IntoElement, LayoutId, ParentElement, Pixels, StyleRefinement, Styled,
    Window, div, px,
};
use std::{cell::Cell, mem, panic::Location, rc::Rc};

#[cfg(test)]
mod tests;

/// One immutable snapshot shared by the Moon and inherited widget readers.
pub(crate) struct ThemeOverride {
    pub(crate) moon: MoonTheme,
    pub(crate) base: BaseTheme,
    pub(crate) scope_key: Option<ElementId>,
    revision: u64,
}

/// Derived float equality rejects even a clone containing NaN. Compare its stable
/// representation only for such inputs, keeping ordinary comparisons allocation-free.
fn same_config(a: &MoonThemeConfig, b: &MoonThemeConfig) -> bool {
    a == b || (a.ne(a) && format!("{a:?}") == format!("{b:?}"))
}

impl ThemeOverride {
    /// Start with the app's settings even when a different window is current.
    fn new(moon: MoonTheme, scope_key: Option<ElementId>, cx: &App) -> Self {
        let mut base = cx.try_global::<BaseTheme>().cloned().unwrap_or_default();
        moon.apply_to_base(&mut base);
        Self {
            moon,
            base,
            scope_key,
            revision: base_revision(cx),
        }
    }

    /// Borrow the active snapshot without incrementing its reference count.
    #[inline]
    pub(crate) fn current(cx: &App) -> Option<&Self> {
        cx.ambient()?.as_ref().downcast_ref()
    }

    /// Read the target window's persistent configuration independently of the caller.
    fn of_window(window: &Window) -> Option<&Self> {
        window.ambient()?.as_ref().downcast_ref()
    }

    /// Capture only a subtree. Window-owned overlays otherwise follow later window changes.
    pub(crate) fn current_scope(cx: &App) -> Option<Rc<Self>> {
        cx.ambient()?
            .clone()
            .downcast::<Self>()
            .ok()
            .filter(|theme| theme.scope_key.is_some())
    }

    /// Equivalent projections can come from different cache entries at the same call site.
    pub(crate) fn same_theme(self: &Rc<Self>, other: &Rc<Self>) -> bool {
        Rc::ptr_eq(self, other)
            || (self.revision == other.revision
                && same_config(&self.moon.config, &other.moon.config))
    }

    /// Keep a menu's opening palette while following window zoom and app-owned settings.
    pub(crate) fn refresh_menu(self: &mut Rc<Self>, cx: &App) {
        let zoom = MoonTheme::content_zoom(cx);
        if self.moon.scale.zoom != zoom || self.revision != base_revision(cx) {
            let config = self.moon.config.clone().with_zoom(zoom);
            *self = Rc::new(Self::new(
                MoonTheme::from_config(config),
                self.scope_key.clone(),
                cx,
            ));
        }
    }

    /// Run one drawing phase with matching theme readers and rem-based layout.
    pub(crate) fn enter<R>(
        self: &Rc<Self>,
        window: &mut Window,
        cx: &mut App,
        f: impl FnOnce(&mut Window, &mut App) -> R,
    ) -> R {
        window.with_ambient(self.clone(), cx, |window, cx| {
            window.with_rem_size(Some(self.base.font_size), |window| f(window, cx))
        })
    }
}

/// Invalidate scoped copies after a base write without notifying any theme observers.
#[derive(Default)]
struct BaseThemeRevision(Cell<u64>);
impl Global for BaseThemeRevision {}

/// Register before consumers so their observers see up-to-date copies. Notifications queued
/// before registration can absorb another write in this update, so also refresh once on defer.
pub(crate) fn init_theme_overrides(cx: &mut App) {
    if cx.has_global::<BaseThemeRevision>() {
        return;
    }
    cx.set_global(BaseThemeRevision::default());
    cx.observe_global::<BaseTheme>(on_base_theme_changed)
        .detach();
    cx.defer(on_base_theme_changed);
}

/// Return zero for callers that use the theme without component initialization.
fn base_revision(cx: &App) -> u64 {
    cx.try_global::<BaseThemeRevision>()
        .map_or(0, |revision| revision.0.get())
}

/// Refresh window copies in place without scheduling a draw or writing to either theme global.
fn on_base_theme_changed(cx: &mut App) {
    let revision = &cx.global::<BaseThemeRevision>().0;
    revision.set(revision.get().wrapping_add(1));
    for handle in cx.windows() {
        let _ = cx.update_window(handle, |_, window, cx| {
            if let Some(theme) = ThemeOverride::of_window(window) {
                let next = ThemeOverride::new(theme.moon.clone(), None, cx);
                window.set_ambient(Some(Rc::new(next)), cx);
            }
        });
    }
}

impl MoonTheme {
    /// Install a theme on one window or pass `None` to follow the app again.
    ///
    /// An equal normalized configuration requests no frame. A change during drawing takes
    /// effect after that draw. Zoom applies at the start of the next frame, for any root.
    /// App-wide writers such as [Self::set_mode] leave this override in place.
    pub fn set_window_config(window: &mut Window, config: Option<MoonThemeConfig>, cx: &mut App) {
        let moon = config.map(Self::from_config);
        match (ThemeOverride::of_window(window), &moon) {
            (None, None) => return,
            (Some(old), Some(new)) if same_config(&old.moon.config, &new.config) => return,
            _ => {}
        }
        if let Some(moon) = moon {
            let theme = Rc::new(ThemeOverride::new(moon, None, cx));
            let rem = theme.base.font_size;
            let zoom = theme.moon.scale.zoom;
            window.set_ambient_with_geometry(Some(theme), rem, zoom, cx);
        } else {
            // Read the destination globals even if the caller is in another window or scope.
            let tokens = cx
                .try_global::<Self>()
                .map(Self::tokens)
                .unwrap_or_default();
            let rem = cx
                .try_global::<BaseTheme>()
                .map_or_else(|| px(tokens.base_font_size()), |base| base.font_size);
            window.set_ambient_with_geometry(None, rem, tokens.zoom(), cx);
        }
    }
}

/// A transparent container that themes its descendants without changing their element ids.
///
/// Build theme-dependent children in a view or `RenderOnce`: expressions evaluated before
/// `.child(...)` see the enclosing theme. Input callbacks registered in the scope, deferred
/// popups, tooltips and context menus inherit it. A GPUI tooltip builder runs in the window
/// context, so read colours in its view. Dialogs, sheets, notifications, native fallback menus,
/// prompts and drag previews use the window theme. Wrap a dialog or sheet body to override it.
///
/// Focus and blur subscriptions belong to the window. A hovered tooltip follows configuration
/// changes immediately, but adding or removing a scope takes effect on the next hover.
/// Give sibling scopes in a loop distinct [Self::id] values to separate their caches and tooltip triggers.
/// Zoom belongs to the window. An enclosing cached view still needs its usual invalidation
/// to pick up app-wide changes to base settings.
pub struct MoonThemeScope {
    source: ScopeSource,
    style: StyleRefinement,
    children: Vec<AnyElement>,
}

/// A user configuration or an existing snapshot carried by a root overlay.
enum ScopeSource {
    Config {
        config: Box<MoonThemeConfig>,
        key: ElementId,
    },
    Captured(Rc<ThemeOverride>),
}

/// Cache the input with inherited zoom before palette normalisation and base projection.
struct ScopeState {
    config: Box<MoonThemeConfig>,
    theme: Rc<ThemeOverride>,
}

impl MoonThemeScope {
    /// Use the call site for state identity. Supply [Self::id] for scopes built in a loop.
    #[track_caller]
    pub fn new(config: MoonThemeConfig) -> Self {
        Self {
            source: ScopeSource::Config {
                config: Box::new(config),
                key: ElementId::CodeLocation(*Location::caller()),
            },
            style: StyleRefinement::default(),
            children: Vec::new(),
        }
    }

    /// Distinguish sibling configurations without adding an id around their children.
    pub fn id(mut self, id: impl Into<ElementId>) -> Self {
        if let ScopeSource::Config { key, .. } = &mut self.source {
            *key = id.into();
        }
        self
    }

    /// Render a detached overlay under its trigger's snapshot.
    fn captured(theme: Rc<ThemeOverride>) -> Self {
        Self {
            source: ScopeSource::Captured(theme),
            style: StyleRefinement::default(),
            children: Vec::new(),
        }
    }

    /// Build and draw a detached overlay under the same trigger snapshot.
    pub(crate) fn build_overlay<E: IntoElement>(
        theme: Rc<ThemeOverride>,
        window: &mut Window,
        cx: &mut App,
        build: impl FnOnce(&mut Window, &mut App) -> E,
    ) -> Self {
        let content = theme.enter(window, cx, build);
        Self::captured(theme).child(content)
    }

    /// Resolve once during layout. The temporary key is popped before visiting children.
    fn resolve(&mut self, window: &mut Window, cx: &App) -> Rc<ThemeOverride> {
        match &mut self.source {
            ScopeSource::Captured(theme) => theme.clone(),
            ScopeSource::Config { config, key } => {
                // Overwrite both ignored zoom fields before comparing, without cloning on hits.
                config.set_zoom(MoonTheme::content_zoom(cx));
                let revision = base_revision(cx);
                window.with_global_id(key.clone(), |id, window| {
                    window.with_element_state::<ScopeState, _>(id, |state, _| {
                        let state = state
                            .filter(|s| {
                                s.theme.revision == revision && same_config(&s.config, config)
                            })
                            .unwrap_or_else(|| {
                                let moon = MoonTheme::from_config((**config).clone());
                                ScopeState {
                                    config: config.clone(),
                                    theme: Rc::new(ThemeOverride::new(moon, Some(key.clone()), cx)),
                                }
                            });
                        (state.theme.clone(), state)
                    })
                })
            }
        }
    }
}

impl ParentElement for MoonThemeScope {
    /// Keep children in insertion order for the styled container.
    fn extend(&mut self, elements: impl IntoIterator<Item = AnyElement>) {
        self.children.extend(elements);
    }
}

impl Styled for MoonThemeScope {
    /// Expose layout and style refinements applied after the theme defaults.
    fn style(&mut self) -> &mut StyleRefinement {
        &mut self.style
    }
}

impl IntoElement for MoonThemeScope {
    type Element = Self;

    /// Avoid the implicit component id so inserting a scope preserves child state.
    fn into_element(self) -> Self {
        self
    }
}

impl Element for MoonThemeScope {
    type RequestLayoutState = AnyElement;
    type PrepaintState = ();

    /// Preserve the surrounding element id path.
    fn id(&self) -> Option<ElementId> {
        None
    }

    /// The call site is a private cache key only.
    fn source_location(&self) -> Option<&'static Location<'static>> {
        None
    }

    /// Lay out the styled container with the resolved font, text colour and rem size.
    fn request_layout(
        &mut self,
        _: Option<&GlobalElementId>,
        _: Option<&InspectorElementId>,
        window: &mut Window,
        cx: &mut App,
    ) -> (LayoutId, Self::RequestLayoutState) {
        let theme = self.resolve(window, cx);
        let mut child = div()
            .font_family(theme.moon.typography.font_family.clone())
            .text_color(theme.base.foreground)
            .refine_style(&self.style)
            .children(mem::take(&mut self.children))
            .into_any_element();
        let layout = theme.enter(window, cx, |window, cx| child.request_layout(window, cx));
        // Keep the private snapshot on the element, outside the public associated type.
        self.source = ScopeSource::Captured(theme);
        (layout, child)
    }

    /// Prepaint the same element under the snapshot chosen during layout.
    fn prepaint(
        &mut self,
        _: Option<&GlobalElementId>,
        _: Option<&InspectorElementId>,
        _: Bounds<Pixels>,
        child: &mut Self::RequestLayoutState,
        window: &mut Window,
        cx: &mut App,
    ) {
        self.resolve(window, cx)
            .enter(window, cx, |window, cx| child.prepaint(window, cx));
    }

    /// Keep paint and listener registration under the same snapshot.
    fn paint(
        &mut self,
        _: Option<&GlobalElementId>,
        _: Option<&InspectorElementId>,
        _: Bounds<Pixels>,
        child: &mut Self::RequestLayoutState,
        _: &mut (),
        window: &mut Window,
        cx: &mut App,
    ) {
        self.resolve(window, cx)
            .enter(window, cx, |window, cx| child.paint(window, cx));
    }
}
