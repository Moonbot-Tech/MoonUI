//! Guards tooltip hover ownership and the surface and arrow under each theme skin.

use super::{MoonTooltipPlacement, MoonTooltipSize, tooltip_arrow_color, tooltip_facet};
use crate::moon::{MoonFacetKind, MoonPalette, MoonSkin, MoonThemeTokens, facet};
use crate::tooltip::{ManagedTooltipExt, Tooltip};
use gpui::{
    AppContext as _, Context, InteractiveElement, IntoElement, Modifiers, ParentElement, Render,
    Styled, VisualTestContext, Window, div, point, px,
};
use std::time::Duration;

/// Two unscoped rows whose hover handlers run in reverse paint order.
struct TooltipRows;

impl Render for TooltipRows {
    /// Give each trigger and its deferred tooltip a distinct selector in the test window.
    fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
        div()
            .flex()
            .flex_col()
            .children(
                [("first", "first-tip"), ("second", "second-tip")].map(|(row, tip)| {
                    div()
                        .id(row)
                        .debug_selector(move || row.into())
                        .relative()
                        .size(px(44.))
                        .managed_tooltip(move |window, cx| {
                            Tooltip::element(move |_, _| {
                                div().debug_selector(move || tip.into()).size(px(12.))
                            })
                            .build(window, cx)
                        })
                }),
            )
    }
}

/// An unconditional leave from the first row cancels the later-painted row's pending
/// tooltip or hides its visible one after the grace period. A real exit must still hide it.
#[gpui::test]
fn unscoped_tooltip_survives_the_previous_rows_leave(cx: &mut gpui::TestAppContext) {
    use crate::moon::{MoonTheme, MoonThemeConfig};

    cx.update(crate::init);
    for config in [
        MoonThemeConfig::moon_terminal(),
        MoonThemeConfig::moon_light(),
    ] {
        cx.update(|cx| MoonTheme::install_config(config, cx));
        for already_visible in [false, true] {
            let window = cx.add_window(|window, cx| {
                let view = cx.new(|_| TooltipRows);
                crate::Root::new(view, window, cx).bordered(false)
            });
            let mut cx = VisualTestContext::from_window(window.into(), cx);
            cx.run_until_parked();
            let settle = |cx: &mut VisualTestContext| {
                cx.dispatcher.advance_clock(Duration::from_secs(1));
                cx.run_until_parked();
            };
            let first = cx.debug_bounds("first").unwrap().center();
            let second = cx.debug_bounds("second").unwrap().center();
            cx.simulate_mouse_move(first, None, Modifiers::none());
            if already_visible {
                settle(&mut cx);
                assert!(cx.debug_bounds("first-tip").is_some());
            }
            cx.simulate_mouse_move(second, None, Modifiers::none());
            settle(&mut cx);
            assert!(
                cx.debug_bounds("second-tip").is_some(),
                "previous row cancelled the new tooltip"
            );
            assert!(cx.debug_bounds("first-tip").is_none());
            cx.simulate_mouse_move(point(px(200.), px(200.)), None, Modifiers::none());
            settle(&mut cx);
            assert!(cx.debug_bounds("second-tip").is_none());
        }
    }
}

const ALL_PLACEMENTS: [MoonTooltipPlacement; 4] = [
    MoonTooltipPlacement::Top,
    MoonTooltipPlacement::Bottom,
    MoonTooltipPlacement::Left,
    MoonTooltipPlacement::Right,
];

/// Theme tokens for `palette` drawn with `skin`, with every length doubled.
fn doubled_skin_tokens(palette: MoonPalette, skin: MoonSkin) -> MoonThemeTokens {
    let mut tokens = MoonThemeTokens {
        palette,
        skin,
        ..MoonThemeTokens::default()
    };
    tokens.scale.ui = 2.0;
    tokens
}

/// A custom tooltip size whose only distinguishing value is its corner radius.
fn custom_size(radius: f32) -> MoonTooltipSize {
    MoonTooltipSize::Custom {
        min_height: 20.0,
        font_size: 10.0,
        line_height: 13.0,
        pad_x: 6.0,
        pad_y: 3.0,
        radius,
        gap: 6.0,
        arrow_size: 6.0,
    }
}

/// Catches `tooltip.rs:tooltip_facet` or `tooltip_arrow_color` ignoring the skin: a flat
/// tooltip would get a gradient popup surface, or an arrow that no longer matches its
/// `shell_high` body.
#[test]
fn a_flat_tooltip_keeps_its_solid_surface_and_matching_arrow() {
    for palette in [MoonPalette::TERMINAL, MoonPalette::LIGHT] {
        let tokens = doubled_skin_tokens(palette, MoonSkin::Flat);
        for size in [
            MoonTooltipSize::Compact,
            MoonTooltipSize::Normal,
            custom_size(3.0),
        ] {
            assert_eq!(tooltip_facet(&tokens, size), None);
        }
        for placement in ALL_PLACEMENTS {
            assert_eq!(
                tooltip_arrow_color(palette, &tokens, placement),
                (palette.shell_high, 0.98)
            );
        }
    }
}

/// Catches `tooltip.rs:tooltip_facet` giving every size one radius, overriding a caller's own
/// radius, or leaving the radius unscaled: a compact tooltip would be rounder than its height
/// allows, and at a doubled UI scale the corners would stay half as round as the box.
#[test]
fn a_faceted_tooltip_is_a_popup_whose_radius_follows_its_size_and_the_ui_scale() {
    let tokens = doubled_skin_tokens(MoonPalette::OBSIDIAN, MoonSkin::Facet);
    let popup = facet(MoonFacetKind::Popup, &tokens);

    for (size, radius) in [
        (MoonTooltipSize::Normal, 16.0),
        (MoonTooltipSize::Compact, 12.0),
        (custom_size(3.0), 6.0),
    ] {
        assert_eq!(
            tooltip_facet(&tokens, size),
            Some((popup.clone(), radius)),
            "{size:?}"
        );
    }
}

/// Catches `tooltip.rs:tooltip_arrow_color` keeping the flat `shell_high` under the Facet skin,
/// or swapping the two ends of the popup fill: the arrow would show as a patch of another
/// colour against the edge of the tooltip it is meant to continue.
#[test]
fn a_faceted_arrow_takes_the_colour_of_the_edge_it_hangs_from() {
    let p = MoonPalette::OBSIDIAN;
    let tokens = doubled_skin_tokens(p, MoonSkin::Facet);

    assert_eq!(
        tooltip_arrow_color(p, &tokens, MoonTooltipPlacement::Top),
        (p.card, 1.0),
        "a tooltip above its target points down, from the dark end of its fill"
    );
    for placement in [
        MoonTooltipPlacement::Bottom,
        MoonTooltipPlacement::Left,
        MoonTooltipPlacement::Right,
    ] {
        assert_eq!(
            tooltip_arrow_color(p, &tokens, placement),
            (p.panel_high, 1.0),
            "{placement:?}"
        );
    }
}
