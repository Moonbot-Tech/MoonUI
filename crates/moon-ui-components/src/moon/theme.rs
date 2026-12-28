use std::{fs, path::Path};

use gpui::{App, Global, SharedString, px};
use serde::{Deserialize, Serialize};

use super::{
    colors::MoonColors,
    foundation::selected_flat,
    foundation::{MoonControlMetrics, MoonSize, ThemeMode},
    skin::MoonSkin,
    tokens::{MoonMetrics, MoonPalette, rgba_from},
};
use crate::theme::{Theme as BaseTheme, ThemeColor, ThemeMode as BaseThemeMode};

mod scope;
pub use scope::MoonThemeScope;
pub(crate) use scope::{ThemeOverride, init_theme_overrides};

/// Geometry, text scaling and the preferred component size tier for a theme.
#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct MoonScale {
    /// Multiplies component geometry: control heights, gaps, paddings and hit areas.
    pub ui: f32,
    /// Multiplies text metrics before applying [`font_delta`].
    pub font: f32,
    /// Adds logical pixels to all Moon text metrics. This is the user-facing
    /// "font +X" knob, kept separate from full UI zoom.
    pub font_delta: f32,
    /// Preferred component density; independent of geometry and text scaling.
    pub tier: MoonSize,
    /// Browser-style page zoom applied to the whole window by `MoonRoot` through
    /// `Window::set_content_zoom`: text, geometry, images and GPU canvases scale together and
    /// every design value reaches the components unscaled. Independent of `ui` (geometry only)
    /// and of `font` / `font_delta` (text only).
    pub zoom: f32,
}

impl Default for MoonScale {
    /// Return unscaled metrics, MoonUI's default medium tier and no window zoom.
    fn default() -> Self {
        Self {
            ui: 1.0,
            font: 1.0,
            font_delta: 0.0,
            tier: MoonSize::default(),
            zoom: 1.0,
        }
    }
}

#[derive(Clone, Copy, Debug)]
pub struct MoonTextMetrics {
    pub font_size: f32,
    pub line_height: f32,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct MoonTypography {
    pub font_family: SharedString,
    pub mono_font_family: SharedString,
    pub font_size: f32,
    pub mono_font_size: f32,
    pub rem_size: f32,
}

impl Default for MoonTypography {
    fn default() -> Self {
        Self {
            font_family: SharedString::from("Inter"),
            mono_font_family: SharedString::from("Geist Mono"),
            font_size: 12.0,
            mono_font_size: 11.0,
            rem_size: 16.0,
        }
    }
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct MoonThemeTokens {
    /// The manner in which this side draws depth; [`MoonSkin::Flat`] unless the theme names one.
    ///
    /// Declared ahead of the tables below: in TOML a table's plain values come before its
    /// sub-tables, and some serializers write fields in declaration order and reject a plain
    /// value that follows a table.
    pub skin: MoonSkin,
    pub palette: MoonPalette,
    pub scale: MoonScale,
    pub metrics: MoonMetrics,
    pub typography: MoonTypography,
    /// Colour roles installed as given, such as [`MoonColors::DARK`].
    ///
    /// `None` resolves the roles from `palette` with [`MoonColors::from_palette`]. When set,
    /// `palette` should be the matching [`MoonColors::to_palette`], so components that still read
    /// palette fields agree with the ones that read roles. Theme files cannot carry roles yet, so
    /// this is skipped when a theme is read or written.
    #[serde(skip)]
    pub colors: Option<MoonColors>,
}

impl Default for MoonThemeTokens {
    fn default() -> Self {
        Self {
            skin: MoonSkin::Flat,
            palette: MoonPalette::TERMINAL,
            scale: MoonScale::default(),
            metrics: MoonMetrics::TERMINAL,
            typography: MoonTypography::default(),
            colors: None,
        }
    }
}

impl MoonThemeTokens {
    /// Return the preferred component tier, without applying UI zoom.
    pub fn tier(&self) -> MoonSize {
        self.scale.tier
    }

    /// Return the window content zoom `MoonRoot` installs, unvalidated.
    ///
    /// No floor here, unlike [`Self::ui`]: `Window::set_content_zoom` rejects an impossible value
    /// itself, and [`MoonThemeConfig::set_zoom`] never stores one.
    pub fn zoom(&self) -> f32 {
        self.scale.zoom
    }

    pub fn ui(&self, value: f32) -> f32 {
        value * self.scale.ui.max(0.25)
    }

    pub fn font(&self, value: f32) -> f32 {
        (value * self.scale.font.max(0.25) + self.scale.font_delta).max(1.0)
    }

    /// Resolve the width scale used by text containers.
    ///
    /// Width follows the configured monospaced body size rather than UI geometry because a
    /// container sized for text must grow with both `font` and `font_delta`.
    ///
    /// Returns:
    ///     The rendered monospaced body size divided by its design-reference size.
    pub fn font_width_scale(&self) -> f32 {
        let base = self.typography.mono_font_size.max(1.0);
        self.font(base) / base
    }

    /// Scale a design-reference text-container width with the active font settings.
    ///
    /// Args:
    ///     value: Width at the configured monospaced body reference size.
    ///
    /// Returns:
    ///     The rendered width after applying the font scale and delta.
    pub fn font_width(&self, value: f32) -> f32 {
        value * self.font_width_scale()
    }

    pub fn line_height(&self, value: f32) -> f32 {
        (value * self.scale.font.max(0.25) + self.scale.font_delta).max(1.0)
    }

    pub fn text(&self, font_size: f32, line_height: f32) -> MoonTextMetrics {
        MoonTextMetrics {
            font_size: self.font(font_size),
            line_height: self.line_height(line_height),
        }
    }

    pub fn font_family(&self, mono: bool) -> SharedString {
        if mono {
            self.typography.mono_font_family.clone()
        } else {
            self.typography.font_family.clone()
        }
    }

    pub fn base_font_size(&self) -> f32 {
        self.font(self.typography.font_size)
    }

    pub fn base_mono_font_size(&self) -> f32 {
        self.font(self.typography.mono_font_size)
    }

    /// Build the base-theme colour table the inherited components paint with from this palette.
    ///
    /// Visible to the Moon module so the colour-role mapping can be checked against it: a role and
    /// the base-theme entry for the same purpose must resolve to the same colour.
    ///
    /// Returns:
    ///     The base-theme colours for this palette.
    pub(super) fn theme_colors(&self) -> ThemeColor {
        let p = self.palette;
        let is_light = p.is_light();
        let selected_tint = selected_flat(p);
        let selected_border = rgba_from(p.accent, 1.0);
        // Two different questions, and answering them with one value is how a selected calendar day
        // ended up unreadable while a selected menu row was fine.
        //
        // `selected_fg` is the ink for a row marked by `selected_background`: an 11% accent tint, so
        // the ink lands on the panel underneath and must stay light in a dark theme. `ink_on_accent`
        // is the ink for a surface actually FILLED with the accent — a calendar day, a pill tab, a
        // checked stepper, a primary tag — where the amber is light and the ink must be dark.
        let selected_fg = rgba_from(p.selected_fg(), 1.0);
        let ink_on_accent = rgba_from(p.ink_on(p.accent), 1.0);
        let ring = if is_light { p.accent } else { p.blue };
        let selection_alpha = if is_light { p.accent_tint_a } else { 0.32 };
        let success = if is_light { p.green_btn } else { p.green };
        let green_text = if is_light { p.green_text } else { p.green };
        let danger_text = if is_light { p.red_text } else { p.red };

        ThemeColor {
            background: rgba_from(p.window, 1.0),
            foreground: rgba_from(p.text, 1.0),
            border: rgba_from(p.border, 1.0),
            accent: rgba_from(p.accent, 1.0),
            accent_foreground: ink_on_accent,
            accordion: rgba_from(p.panel, 1.0),
            accordion_hover: rgba_from(p.panel_head, 1.0),
            button_primary: rgba_from(p.accent, 1.0),
            button_primary_active: rgba_from(p.accent, 0.92),
            button_primary_foreground: ink_on_accent,
            button_primary_hover: rgba_from(p.accent, 0.82),
            group_box: rgba_from(p.panel, 1.0),
            group_box_foreground: rgba_from(p.text, 1.0),
            caret: rgba_from(p.text, 1.0),
            chart_1: rgba_from(p.blue, 1.0),
            chart_2: rgba_from(p.green, 1.0),
            chart_3: rgba_from(p.amber, 1.0),
            chart_4: rgba_from(p.orange, 1.0),
            chart_5: rgba_from(p.red, 1.0),
            chart_bullish: rgba_from(p.green, 1.0),
            chart_bearish: rgba_from(p.orange, 1.0),
            danger: rgba_from(p.red, 1.0),
            danger_active: rgba_from(p.red, 0.92),
            danger_foreground: rgba_from(p.text, 1.0),
            danger_hover: rgba_from(p.red, 0.72),
            description_list_label: rgba_from(p.panel, 1.0),
            description_list_label_foreground: rgba_from(p.text_soft, 1.0),
            drag_border: rgba_from(p.accent, 1.0),
            drop_target: rgba_from(p.accent, 0.18),
            info: rgba_from(p.blue, 0.12),
            info_active: rgba_from(p.blue, 0.18),
            info_foreground: rgba_from(p.blue, 1.0),
            info_hover: rgba_from(p.blue, 0.16),
            input: rgba_from(p.panel_head, 1.0),
            link: rgba_from(p.blue, 1.0),
            link_active: rgba_from(p.blue, 0.86),
            link_hover: rgba_from(p.blue, 0.82),
            list: rgba_from(p.panel, 1.0),
            list_active: selected_tint,
            list_active_border: selected_border,
            list_even: rgba_from(p.row_alt, 1.0),
            list_head: rgba_from(p.head_row, 1.0),
            list_hover: rgba_from(p.panel_head, 1.0),
            muted: rgba_from(p.panel_head, 1.0),
            muted_foreground: rgba_from(p.text_muted, 1.0),
            popover: rgba_from(p.panel_head, 1.0),
            popover_foreground: rgba_from(p.text, 1.0),
            primary: rgba_from(p.accent, 1.0),
            primary_active: rgba_from(p.accent, 0.92),
            primary_foreground: ink_on_accent,
            primary_hover: rgba_from(p.accent, 0.82),
            progress_bar: rgba_from(p.green, 1.0),
            ring: rgba_from(ring, 1.0),
            scrollbar: rgba_from(p.panel_head, 0.34),
            scrollbar_thumb: rgba_from(p.text_soft, 0.60),
            scrollbar_thumb_hover: rgba_from(p.text_soft, 0.72),
            secondary: rgba_from(p.panel, 1.0),
            secondary_active: rgba_from(p.panel_head, 1.0),
            secondary_foreground: rgba_from(p.text_soft, 1.0),
            secondary_hover: rgba_from(p.panel_head, 1.0),
            selection: rgba_from(ring, selection_alpha),
            sidebar: rgba_from(p.chrome, 1.0),
            sidebar_accent: selected_tint,
            sidebar_accent_foreground: selected_fg,
            sidebar_border: rgba_from(p.border, 1.0),
            sidebar_foreground: rgba_from(p.text_soft, 1.0),
            sidebar_primary: rgba_from(p.accent, 1.0),
            sidebar_primary_foreground: ink_on_accent,
            skeleton: rgba_from(p.panel_head, 1.0),
            slider_bar: rgba_from(p.border, 1.0),
            slider_thumb: rgba_from(p.accent, 1.0),
            success: rgba_from(success, 1.0),
            success_foreground: rgba_from(if is_light { p.on_accent } else { p.text }, 1.0),
            success_hover: rgba_from(success, 0.72),
            success_active: rgba_from(success, 0.92),
            switch: rgba_from(p.panel_head, 1.0),
            switch_thumb: rgba_from(p.text_soft, 1.0),
            tab: rgba_from(p.chrome, 1.0),
            tab_active: rgba_from(p.panel, 1.0),
            tab_active_foreground: rgba_from(p.text, 1.0),
            tab_bar: rgba_from(p.tabbar, 1.0),
            tab_bar_segmented: rgba_from(p.panel, 1.0),
            tab_foreground: rgba_from(p.text_soft, 1.0),
            table: rgba_from(p.card, 1.0),
            table_active: selected_tint,
            table_active_border: selected_border,
            table_even: rgba_from(p.row_alt, 1.0),
            table_head: rgba_from(p.head_row, 1.0),
            table_head_foreground: rgba_from(p.text_soft, 1.0),
            table_foot: rgba_from(p.head_row, 1.0),
            table_foot_foreground: rgba_from(p.text_soft, 1.0),
            table_hover: rgba_from(p.table_hover, 1.0),
            table_row_border: rgba_from(p.row_line, 1.0),
            title_bar: rgba_from(p.chrome, 1.0),
            title_bar_border: rgba_from(p.border, 1.0),
            status_bar: rgba_from(p.chrome, 1.0),
            status_bar_border: rgba_from(p.border, 1.0),
            tiles: rgba_from(p.panel, 1.0),
            warning: rgba_from(p.amber, 1.0),
            warning_active: rgba_from(p.orange, 1.0),
            warning_hover: rgba_from(p.amber, 0.72),
            warning_foreground: rgba_from(p.text, 1.0),
            overlay: rgba_from(p.shell, 0.72),
            window_border: rgba_from(p.border, 1.0),
            red: rgba_from(danger_text, 1.0),
            red_light: rgba_from(danger_text, 0.72),
            green: rgba_from(green_text, 1.0),
            green_light: rgba_from(green_text, 0.72),
            blue: rgba_from(p.blue, 1.0),
            blue_light: rgba_from(p.blue, 0.72),
            yellow: rgba_from(p.yellow, 1.0),
            yellow_light: rgba_from(p.yellow, 0.72),
            magenta: rgba_from(p.orange, 1.0),
            magenta_light: rgba_from(p.orange, 0.72),
            cyan: rgba_from(p.blue, 1.0),
            cyan_light: rgba_from(p.blue, 0.72),
        }
    }

    pub fn fit_height(&self, base_height: f32, base_line_height: f32, base_pad_y: f32) -> f32 {
        self.ui(base_height)
            .max(self.line_height(base_line_height) + self.ui(base_pad_y) * 2.0)
    }

    /// The band base this tier draws, derived from the Standard design's slack.
    ///
    /// At `Xs` the Standard base's slack around the `Sm` metric is kept around the `Xs` metric;
    /// every other tier returns `standard_base` unchanged, so Standard and Large never move.
    pub fn tier_band_base(&self, standard_base: f32, metric: fn(MoonControlMetrics) -> f32) -> f32 {
        if self.tier() == MoonSize::Xs {
            metric(MoonSize::Xs.control_metrics())
                + (standard_base - metric(MoonSize::Sm.control_metrics()))
        } else {
            standard_base
        }
    }

    /// [`Self::fit_height`] with the vertical padding derived from the base instead of passed in.
    ///
    /// Every existing caller's pad literal is exactly `(base - line) / 2` — 6.5 = (26-13)/2,
    /// 5.5 = (25-14)/2 — so this is an identity at `Sm` and `Md` for every caller.
    /// Because the pad is exactly half the slack, at `Xs` (font_delta 0) it returns exactly
    /// `base_height`: the Compact rendered value IS the Xs base.
    pub fn fit_band(&self, base_height: f32, base_line_height: f32) -> f32 {
        self.fit_height(
            base_height,
            base_line_height,
            (base_height - base_line_height) * 0.5,
        )
    }

    pub fn table_row_base(&self) -> f32 {
        self.tier_band_base(self.metrics.table_row_h, |m| m.line_height)
    }

    pub fn table_header_base(&self) -> f32 {
        self.tier_band_base(self.metrics.table_header_h, |m| m.line_height)
    }

    pub fn table_row_height(&self) -> f32 {
        self.fit_band(self.table_row_base(), 14.0)
    }

    pub fn table_header_height(&self) -> f32 {
        self.fit_band(self.table_header_base(), 11.0)
    }
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct MoonThemeConfig {
    pub mode: ThemeMode,
    pub dark: MoonThemeTokens,
    pub light: MoonThemeTokens,
}

impl Default for MoonThemeConfig {
    fn default() -> Self {
        Self {
            mode: ThemeMode::Dark,
            dark: MoonThemeTokens::default(),
            light: MoonThemeTokens {
                skin: MoonSkin::Flat,
                palette: MoonPalette::LIGHT,
                scale: MoonScale::default(),
                metrics: MoonMetrics::TERMINAL,
                typography: MoonTypography::default(),
                colors: None,
            },
        }
    }
}

impl MoonThemeConfig {
    /// Set the preferred component tier on both dark and light theme tokens.
    pub fn set_tier(&mut self, tier: MoonSize) {
        self.dark.scale.tier = tier;
        self.light.scale.tier = tier;
    }

    /// Return this configuration with the supplied tier on both themes.
    pub fn with_tier(mut self, tier: MoonSize) -> Self {
        self.set_tier(tier);
        self
    }

    pub fn moon_terminal() -> Self {
        toml::from_str(include_str!("../../themes/moon-terminal.toml"))
            .expect("bundled moon-terminal theme must parse")
    }

    pub fn moon_light() -> Self {
        toml::from_str(include_str!("../../themes/moon-light.toml"))
            .expect("bundled moon-light theme must parse")
    }

    /// The middle theme — [`MoonPalette::GRAPHITE`] on the DARK side, `LIGHT` on the light side.
    ///
    /// `mode` is `Dark`, and that is not a placeholder: Graphite IS a dark theme, just a softer
    /// one, so it takes the dark colour set everywhere a consumer branches on
    /// [`MoonPalette::is_light`]. A host that needs to know Graphite specifically asks its own
    /// settings, not this config's `mode`.
    pub fn moon_graphite() -> Self {
        toml::from_str(include_str!("../../themes/moon-graphite.toml"))
            .expect("bundled moon-graphite theme must parse")
    }

    /// The faceted theme — [`MoonPalette::OBSIDIAN`] drawn with [`MoonSkin::Facet`] on the DARK
    /// side, `LIGHT` with the flat skin on the light side.
    ///
    /// `mode` is `Dark`, for the reason [`Self::moon_graphite`] gives: Obsidian is a dark theme
    /// by its own colours. It is the only bundled theme whose file names a skin, so it is the
    /// only one a component draws faceted; the skin is per side, and switching this theme to
    /// its light side returns to the flat look.
    pub fn moon_obsidian() -> Self {
        toml::from_str(include_str!("../../themes/moon-obsidian.toml"))
            .expect("bundled moon-obsidian theme must parse")
    }

    /// The colour modes: [`MoonColors::DARK`] on the dark side and [`MoonColors::LIGHT`] on the
    /// light side, in `Dark` mode.
    ///
    /// Each side installs its roles as given, so components that paint with roles show the modes
    /// exactly, and pairs them with the palette derived from those roles, so components that still
    /// read palette fields take on the same colours. Scale, metrics and typography are the
    /// defaults.
    ///
    /// Returns:
    ///     The configuration for both colour modes.
    pub fn moon_color_modes() -> Self {
        let side = |colors: MoonColors| MoonThemeTokens {
            palette: colors.to_palette(),
            colors: Some(colors),
            ..MoonThemeTokens::default()
        };
        Self {
            mode: ThemeMode::Dark,
            dark: side(MoonColors::DARK),
            light: side(MoonColors::LIGHT),
        }
    }

    /// Set the font delta on both themes, refusing a value that cannot render.
    ///
    /// [`MoonScale::font_delta`] is added directly into every text metric, so a non-finite value
    /// does not produce a visibly wrong size a caller might notice — it propagates into layout
    /// dimensions. Such a value only ever arrives from a config file or an arithmetic slip, never
    /// as a deliberate choice, so it is replaced by the default rather than stored.
    ///
    /// `0.0` is kept: it means "no adjustment", which is a real setting.
    pub fn set_font_delta(&mut self, font_delta: f32) {
        let font_delta = if font_delta.is_finite() {
            font_delta
        } else {
            MoonScale::default().font_delta
        };
        self.dark.scale.font_delta = font_delta;
        self.light.scale.font_delta = font_delta;
    }

    pub fn with_font_delta(mut self, font_delta: f32) -> Self {
        self.set_font_delta(font_delta);
        self
    }

    /// Set the UI geometry scale on both themes, refusing a value that cannot be a scale.
    ///
    /// This one fails quietly rather than loudly, which is why it is guarded here. [`MoonScale::ui`]
    /// multiplies control heights, gaps, paddings and hit areas alike, and [`MoonThemeTokens::ui`]
    /// floors the factor at `0.25` — so a stored `0.0` does not blank the window or panic. It
    /// renders the entire interface at a quarter size, with hit rectangles too small to click,
    /// which a user reads as a frozen application rather than as a bad setting. Worse, the settings
    /// screen that would repair it is unusable too. Zero, negatives and non-finite values are
    /// therefore replaced by the default instead of being stored.
    ///
    /// Only impossible values are rejected. An unusual but positive scale is a legitimate choice
    /// and is stored verbatim — a consumer may be persisting it, and silently rewriting it to fit
    /// an assumed range would destroy that setting rather than protect it.
    pub fn set_ui_scale(&mut self, ui_scale: f32) {
        let ui_scale = if ui_scale.is_finite() && ui_scale > 0.0 {
            ui_scale
        } else {
            MoonScale::default().ui
        };
        self.dark.scale.ui = ui_scale;
        self.light.scale.ui = ui_scale;
    }

    pub fn with_ui_scale(mut self, ui_scale: f32) -> Self {
        self.set_ui_scale(ui_scale);
        self
    }

    /// Set the window content zoom on both themes, refusing a value that cannot be a zoom.
    ///
    /// Same guard as [`Self::set_ui_scale`], for the same reason: a stored zero or a negative
    /// number would not fail loudly, it would render every window at nothing and take the
    /// settings screen that could repair it along. Zero, negatives and non-finite values are
    /// replaced by the default; any positive value is stored verbatim, because a consumer may be
    /// persisting a deliberate choice outside whatever range its own slider offers. No range
    /// beyond that is enforced here: a consumer that persists the value keeps it within the range
    /// its own control offers.
    pub fn set_zoom(&mut self, zoom: f32) {
        let zoom = normalized_zoom(zoom);
        self.dark.scale.zoom = zoom;
        self.light.scale.zoom = zoom;
    }

    /// Return this configuration with the supplied window content zoom on both themes.
    pub fn with_zoom(mut self, zoom: f32) -> Self {
        self.set_zoom(zoom);
        self
    }
}

/// `zoom` when it can be a zoom, the default when it cannot; see [`MoonThemeConfig::set_zoom`].
fn normalized_zoom(zoom: f32) -> f32 {
    if zoom.is_finite() && zoom > 0.0 {
        zoom
    } else {
        MoonScale::default().zoom
    }
}

#[derive(Clone, Debug)]
pub struct MoonTheme {
    pub mode: ThemeMode,
    /// The active side's skin; see [`MoonThemeTokens::skin`].
    pub skin: MoonSkin,
    pub palette: MoonPalette,
    pub scale: MoonScale,
    pub metrics: MoonMetrics,
    pub typography: MoonTypography,
    /// The active side's installed colour roles; see [`MoonThemeTokens::colors`].
    pub colors: Option<MoonColors>,
    pub config: MoonThemeConfig,
}

impl Global for MoonTheme {}

impl Default for MoonTheme {
    fn default() -> Self {
        Self::from_config(MoonThemeConfig::default())
    }
}

impl MoonTheme {
    pub fn from_config(config: MoonThemeConfig) -> Self {
        let mut config = config;
        config.dark.palette = config.dark.palette.with_legacy_defaults();
        config.light.palette = config.light.palette.with_legacy_defaults();
        // A theme file bypasses `set_zoom`. An impossible zoom is normalized here for the reason
        // that setter refuses one, so the tokens never report a zoom no window will take.
        config.dark.scale.zoom = normalized_zoom(config.dark.scale.zoom);
        config.light.scale.zoom = normalized_zoom(config.light.scale.zoom);
        let tokens = match config.mode {
            ThemeMode::Light => config.light.clone(),
            ThemeMode::Dark | ThemeMode::System => config.dark.clone(),
        };
        Self {
            mode: config.mode,
            skin: tokens.skin,
            palette: tokens.palette,
            scale: tokens.scale,
            metrics: tokens.metrics,
            typography: tokens.typography,
            colors: tokens.colors,
            config,
        }
    }

    pub fn install(cx: &mut App) {
        if !cx.has_global::<Self>() {
            let theme = Self::default();
            theme.sync_base_theme(cx);
            cx.set_global(theme);
        }
    }

    /// Install the app theme and refresh all windows, preserving their individual overrides.
    /// Each Moon root applies its resolved zoom when it renders.
    pub fn install_config(config: MoonThemeConfig, cx: &mut App) {
        let theme = Self::from_config(config);
        theme.sync_base_theme(cx);
        cx.set_global(theme);
        cx.refresh_windows();
    }

    pub fn load_toml(path: impl AsRef<Path>) -> Result<MoonThemeConfig, MoonThemeConfigError> {
        let text = fs::read_to_string(path).map_err(MoonThemeConfigError::Io)?;
        toml::from_str(&text).map_err(MoonThemeConfigError::Toml)
    }

    pub fn install_toml(path: impl AsRef<Path>, cx: &mut App) -> Result<(), MoonThemeConfigError> {
        let config = Self::load_toml(path)?;
        Self::install_config(config, cx);
        Ok(())
    }

    /// Resolve the innermost scope, then the current window, then the installed app theme.
    /// Use `cx.global::<MoonTheme>()` to read the installed app theme directly.
    pub fn global(cx: &App) -> Option<&Self> {
        ThemeOverride::current(cx)
            .map(|theme| &theme.moon)
            .or_else(|| cx.try_global::<Self>())
    }

    /// Read the current window's configured zoom without cloning tokens. Scopes inherit
    /// that zoom. With no theme installed the default is `1.0`.
    pub fn content_zoom(cx: &App) -> f32 {
        Self::global(cx)
            .map(|theme| theme.scale.zoom)
            .unwrap_or(1.0)
    }

    /// Mutate the app theme even when called inside a window or subtree override.
    pub fn global_mut(cx: &mut App) -> &mut Self {
        if !cx.has_global::<Self>() {
            cx.set_global(Self::default());
        }
        cx.global_mut::<Self>()
    }

    /// Switch the app's mode and refresh windows without changing their overrides.
    pub fn set_mode(mode: ThemeMode, cx: &mut App) {
        let config = {
            let theme = Self::global_mut(cx);
            theme.config.mode = mode;
            theme.config.clone()
        };
        let next = Self::from_config(config);
        next.sync_base_theme(cx);
        *Self::global_mut(cx) = next;
        cx.refresh_windows();
    }

    /// Return the resolved scope, window or app tokens, falling back to default tokens.
    pub fn active_tokens(cx: &App) -> MoonThemeTokens {
        Self::global(cx)
            .map(|theme| theme.tokens())
            .unwrap_or_default()
    }

    fn tokens(&self) -> MoonThemeTokens {
        MoonThemeTokens {
            skin: self.skin,
            palette: self.palette,
            scale: self.scale,
            metrics: self.metrics,
            typography: self.typography.clone(),
            colors: self.colors,
        }
    }

    /// Synchronize the shared base theme on an app-wide write.
    fn sync_base_theme(&self, cx: &mut App) {
        if !cx.has_global::<BaseTheme>() {
            cx.set_global(BaseTheme::default());
        }
        self.apply_to_base(BaseTheme::global_mut(cx));
    }

    /// Project Moon-owned fields onto a base theme while retaining its app-owned settings.
    fn apply_to_base(&self, base: &mut BaseTheme) {
        let tokens = self.tokens();
        base.mode = match self.mode {
            ThemeMode::Light => BaseThemeMode::Light,
            ThemeMode::Dark | ThemeMode::System => BaseThemeMode::Dark,
        };
        base.font_family = tokens.typography.font_family.clone();
        base.mono_font_family = tokens.typography.mono_font_family.clone();
        base.font_size = px(tokens.base_font_size());
        base.mono_font_size = px(tokens.base_mono_font_size());
        base.radius = px(tokens.ui(self.metrics.button_radius));
        base.radius_lg = px(tokens.ui(self.metrics.container_radius));
        base.colors = tokens.theme_colors();
    }
}

#[derive(Debug)]
pub enum MoonThemeConfigError {
    Io(std::io::Error),
    Toml(toml::de::Error),
}

impl std::fmt::Display for MoonThemeConfigError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::Io(err) => write!(f, "failed to read Moon theme config: {err}"),
            Self::Toml(err) => write!(f, "failed to parse Moon theme config TOML: {err}"),
        }
    }
}

impl std::error::Error for MoonThemeConfigError {}

#[cfg(test)]
mod tests;
