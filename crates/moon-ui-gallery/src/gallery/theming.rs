//! The Overlays page compares a local subtree with the gallery and a separate window.

use super::*;
use moon_ui::MoonThemeScope;

/// Start the comparison on the opposite side of the active palette.
pub(super) fn contrasting_style(cx: &App) -> GalleryStyle {
    if MoonPalette::active(cx).is_light() {
        GalleryStyle::Dark
    } else {
        GalleryStyle::Light
    }
}

/// Keep the app's typography and density when switching a local style.
fn local_config(style: GalleryStyle, cx: &App) -> MoonThemeConfig {
    style.config(cx.global::<MoonTheme>().config.clone())
}

impl Gallery {
    /// Compare identical controls and offer an independent window without changing the app.
    pub(super) fn render_theming(&self, cx: &mut Context<Self>) -> impl IntoElement {
        let tokens = MoonTheme::active_tokens(cx);
        let picker = MoonDropdown::new("scope-style")
            .label(self.scope_style.name())
            .trigger_variant(MoonButtonVariant::Panel)
            .trigger_caret(true)
            .fit_trigger_width(88., 160.)
            .fit_menu_width(120., 200.)
            .items(GalleryStyle::menu_items(self.scope_style))
            .on_select(cx.listener(|this, key: &SharedString, _, cx| {
                if let Some(style) = GalleryStyle::from_name(key) {
                    this.scope_style = style;
                    cx.notify();
                }
            }));

        h_flex()
            .items_stretch()
            .flex_wrap()
            .gap(px(tokens.ui(10.)))
            .child(
                card("One subtree", cx).flex_1().child(
                    h_flex()
                        .items_stretch()
                        .flex_wrap()
                        .gap(px(tokens.ui(10.)))
                        .child(
                            div()
                                .flex_1()
                                .min_w(px(tokens.ui(320.)))
                                .child(ThemeSample {
                                    id: "gallery",
                                    label: "Gallery style",
                                    style: MoonBadge::new(self.style.name()).into_any_element(),
                                }),
                        )
                        .child(
                            MoonThemeScope::new(local_config(self.scope_style, cx))
                                .flex_1()
                                .min_w(px(tokens.ui(320.)))
                                .child(ThemeSample {
                                    id: "subtree",
                                    label: "Local style",
                                    style: picker.into_any_element(),
                                }),
                        ),
                ),
            )
            .child(
                card("One window", cx)
                    .child(
                        MoonText::new("Independent theme")
                            .uppercase(false)
                            .color(tokens.palette.text_soft),
                    )
                    .child(
                        MoonButton::new("open-theme-window")
                            .label("Open window")
                            .variant(MoonButtonVariant::Solid)
                            .on_click(cx.listener(|this, _, window, cx| {
                                let tokens = MoonTheme::active_tokens(cx);
                                let bounds = Bounds::centered(
                                    window.display(cx).map(|display| display.id()),
                                    size(px(tokens.ui(520.)), px(tokens.ui(270.))),
                                    cx,
                                );
                                let options = WindowOptions {
                                    window_bounds: Some(WindowBounds::Windowed(bounds)),
                                    window_min_size: Some(size(
                                        px(tokens.ui(380.)),
                                        px(tokens.ui(220.)),
                                    )),
                                    titlebar: Some(TitlebarOptions {
                                        title: Some("MoonUI theme preview".into()),
                                        ..Default::default()
                                    }),
                                    ..Default::default()
                                };
                                let config = local_config(contrasting_style(cx), cx);
                                if cx
                                    .open_window(options, move |window, cx| {
                                        MoonTheme::set_window_config(window, Some(config), cx);
                                        let view = cx.new(|_| ThemeWindow);
                                        cx.new(|cx| Root::new(view, window, cx))
                                    })
                                    .is_err()
                                {
                                    this.push_event("Could not open the theme preview", cx);
                                }
                            })),
                    ),
            )
    }
}

/// Resolve the sample's colours and transient controls only after entering the scope.
#[derive(IntoElement)]
struct ThemeSample {
    id: &'static str,
    label: &'static str,
    style: gpui::AnyElement,
}

impl RenderOnce for ThemeSample {
    /// Keep each copy's input, selection, toggle and overlays independent across style changes.
    fn render(self, window: &mut Window, cx: &mut App) -> impl IntoElement {
        let tokens = MoonTheme::active_tokens(cx);
        let p = tokens.palette;
        let id = |part: &str| SharedString::from(format!("theme-{}-{part}", self.id));
        let frequency =
            window.use_keyed_state(id("frequency"), cx, |_, _| SharedString::from("Daily"));
        let selected = frequency.read(cx).clone();
        let paused = window.use_keyed_state(id("paused"), cx, |_, _| false);
        let is_paused = *paused.read(cx);
        let summary = if is_paused {
            "Reports paused".to_owned()
        } else {
            format!("{selected} reports")
        };

        v_flex()
            .gap(px(tokens.ui(8.)))
            .p(px(tokens.ui(10.)))
            .rounded(px(tokens.ui(6.)))
            .bg(rgb(p.shell))
            .child(
                h_flex()
                    .justify_between()
                    .min_h(px(tokens.ui(tokens.tier().control_metrics().height)))
                    .child(
                        MoonText::new(self.label)
                            .uppercase(false)
                            .color(p.text)
                            .weight(700.),
                    )
                    .child(self.style),
            )
            .child(
                h_flex()
                    .gap(px(tokens.ui(6.)))
                    .flex_wrap()
                    .child(
                        div().flex_1().min_w(px(tokens.ui(76.))).child(
                            MoonInput::new(id("name"))
                                .placeholder("Report name")
                                .default_value("Activity"),
                        ),
                    )
                    .child(
                        MoonDropdown::new(id("period"))
                            .label(selected.clone())
                            .trigger_caret(true)
                            .fit_trigger_width(76., 112.)
                            .items(["Daily", "Weekly", "Monthly"].map(|name| {
                                MoonMenuItem::new(name).selected(name == selected.as_ref())
                            }))
                            .on_select(move |key, _, cx| {
                                frequency.update(cx, |value, cx| {
                                    *value = key.clone();
                                    cx.notify();
                                });
                            }),
                    )
                    .child(
                        MoonButton::new(id("toggle"))
                            .label(if is_paused { "Resume" } else { "Pause" })
                            .variant(MoonButtonVariant::Solid)
                            .tooltip(if is_paused {
                                "Resume reports"
                            } else {
                                "Pause reports"
                            })
                            .on_click(move |_, _, cx| {
                                paused.update(cx, |value, cx| {
                                    *value = !*value;
                                    cx.notify();
                                });
                            }),
                    )
                    .child(
                        MoonPopover::new(id("popover"))
                            .placement(MoonPopoverPlacement::TopEnd)
                            .content_width_ui(160.)
                            .trigger(
                                MoonButton::new(id("details"))
                                    .label("Details")
                                    .variant(MoonButtonVariant::Panel)
                                    .tooltip("Show report schedule"),
                            )
                            .content(MoonText::new(summary).uppercase(false).color(p.text)),
                    ),
            )
    }
}

/// A second root that can resume following the gallery at any time.
struct ThemeWindow;

impl Render for ThemeWindow {
    /// Apply changes only to this window and reflect the resolved palette in the sample.
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let tokens = MoonTheme::active_tokens(cx);
        let follows_app = window.ambient().is_none();
        let light = tokens.palette.is_light();
        v_flex()
            .size_full()
            .justify_center()
            .p(px(tokens.ui(20.)))
            .gap(px(tokens.ui(14.)))
            .child(
                h_flex()
                    .flex_wrap()
                    .gap(px(tokens.ui(8.)))
                    .children([GalleryStyle::Dark, GalleryStyle::Light].map(|style| {
                        MoonButton::new(style.name())
                            .label(style.name())
                            .selected(!follows_app && light == (style == GalleryStyle::Light))
                            .on_click(move |_, window, cx| {
                                MoonTheme::set_window_config(
                                    window,
                                    Some(local_config(style, cx)),
                                    cx,
                                );
                            })
                    }))
                    .child(
                        MoonButton::new("follow-app")
                            .label("Use app theme")
                            .selected(follows_app)
                            .on_click(|_, window, cx| {
                                MoonTheme::set_window_config(window, None, cx)
                            }),
                    ),
            )
            .child(ThemeSample {
                id: "window",
                label: "Window style",
                style: MoonBadge::new(if light { "Light" } else { "Dark" }).into_any_element(),
            })
    }
}
