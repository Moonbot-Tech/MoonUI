use gpui::{App, Hsla, rgb, rgba};
use serde::{Deserialize, Serialize};

#[derive(Clone, Copy, Debug, Serialize, Deserialize)]
pub struct MoonRect {
    /// GPUI logical pixels, matching CSS px in the designer reference at 1x.
    /// This is not a physical monitor pixel coordinate.
    pub x: f32,
    pub y: f32,
    pub w: f32,
    pub h: f32,
}

impl MoonRect {
    pub const fn new(x: f32, y: f32, w: f32, h: f32) -> Self {
        Self { x, y, w, h }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct MoonPalette {
    pub shell: u32,
    pub shell_high: u32,
    pub window: u32,
    pub surface: u32,
    pub panel: u32,
    pub panel_high: u32,
    pub chrome: u32,
    pub tabbar: u32,
    pub panel_head: u32,
    pub gutter: u32,
    pub chart_bg: u32,
    pub card: u32,
    pub row_alt: u32,
    pub head_row: u32,
    pub border: u32,
    pub border_soft: u32,
    pub border_card: u32,
    pub border_hover: u32,
    pub row_line: u32,
    pub shadow: u32,
    pub overlay: u32,
    pub on_accent: u32,
    pub text: u32,
    pub text_soft: u32,
    pub text_dim: u32,
    pub text_muted: u32,
    pub text_faint: u32,
    pub table_head: u32,
    pub table_body: u32,
    pub table_selected: u32,
    /// Row hover fill for data tables: one step off the row surface in EITHER theme, so a
    /// hovered row is visible on a white light-theme table (where `panel_high` is itself white).
    pub table_hover: u32,
    pub green: u32,
    pub green_btn: u32,
    pub green_text: u32,
    pub red: u32,
    pub red_text: u32,
    pub red_soft_bd: u32,
    pub orange: u32,
    pub amber: u32,
    pub blue: u32,
    pub accent: u32,
    pub accent_fg: u32,
    pub accent_tint_a: f32,
    pub yellow: u32,
}

#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct MoonMetrics {
    pub header_top_h: f32,
    pub toolbar_h: f32,
    pub status_h: f32,
    pub dock_tab_h: f32,
    pub table_header_h: f32,
    pub table_row_h: f32,
    pub button_radius: f32,
    pub container_radius: f32,
    pub hairline: f32,
}

impl MoonMetrics {
    /// Geometry extracted from `MoonBot Terminal Design.html` at 1x CSS px.
    pub const TERMINAL: Self = Self {
        header_top_h: 32.0,
        toolbar_h: 32.0,
        status_h: 22.0,
        dock_tab_h: 26.0,
        table_header_h: 26.0,
        table_row_h: 25.0,
        button_radius: 4.0,
        container_radius: 8.0,
        hairline: 1.0,
    };

    pub fn active(cx: &App) -> Self {
        super::theme::MoonTheme::global(cx)
            .map(|theme| theme.metrics)
            .unwrap_or(Self::TERMINAL)
    }
}

impl MoonPalette {
    pub const TERMINAL: Self = Self {
        shell: 0x131416,
        shell_high: 0x1A1C1F,
        window: 0x131416,
        surface: 0x16181B,
        panel: 0x20232A,
        panel_high: 0x22252B,
        chrome: 0x1A1C1F,
        tabbar: 0x1A1C1F,
        panel_head: 0x22252B,
        gutter: 0x0F1012,
        chart_bg: 0x16181B,
        card: 0x1A1C1F,
        row_alt: 0x1A1C1F,
        head_row: 0x20232A,
        border: 0x2A2D31,
        border_soft: 0x2A2D31,
        border_card: 0x2A2D31,
        border_hover: 0x343840,
        row_line: 0x2A2D31,
        shadow: 0x000000,
        overlay: 0xFFFFFF,
        on_accent: 0xFFFFFF,
        text: 0xE8E4DC,
        text_soft: 0x97928A,
        text_dim: 0xE8E4DC,
        text_muted: 0x7D7669,
        text_faint: 0x7D7669,
        table_head: 0x20232A,
        table_body: 0x1A1C1F,
        table_selected: 0xFFB347,
        table_hover: 0x22252B,
        green: 0x1E8C5B,
        green_btn: 0x1E8C5B,
        green_text: 0x1E8C5B,
        red: 0xE5484D,
        red_text: 0xE5484D,
        red_soft_bd: 0xE5484D,
        orange: 0xFF8E5A,
        amber: 0xFFB347,
        blue: 0x7FC9FF,
        accent: 0xFFB347,
        accent_fg: 0xFFCF94,
        accent_tint_a: 0.11,
        yellow: 0xFFD93D,
    };

    pub const LIGHT: Self = Self {
        shell: 0xF3F5F7,
        shell_high: 0xFAFBFC,
        window: 0xF7F8FA,
        surface: 0xFFFFFF,
        panel: 0xF8FAFC,
        panel_high: 0xFFFFFF,
        chrome: 0xF5F7FA,
        tabbar: 0xF2F5F8,
        panel_head: 0xF5F7FA,
        gutter: 0xEEF2F6,
        chart_bg: 0xFFFFFF,
        card: 0xFFFFFF,
        row_alt: 0xFCFDFE,
        head_row: 0xF3F6F8,
        border: 0xD5DBE1,
        border_soft: 0xE1E5EA,
        border_card: 0xDCE2E8,
        border_hover: 0xB8C2CC,
        row_line: 0xECEFF2,
        shadow: 0x000000,
        overlay: 0x000000,
        on_accent: 0xFFFFFF,
        text: 0x17202A,
        text_soft: 0x4B5865,
        text_dim: 0x2D3945,
        text_muted: 0x768391,
        text_faint: 0x98A3AE,
        table_head: 0xF3F6F8,
        table_body: 0xFFFFFF,
        table_selected: 0x009DFF,
        table_hover: 0xEEF2F6,
        green: 0x178A57,
        green_btn: 0x178A57,
        green_text: 0x0E6E45,
        red: 0xD2483F,
        red_text: 0xB7352F,
        red_soft_bd: 0xE1B5B0,
        orange: 0xD18A2B,
        amber: 0xB97824,
        blue: 0x2B6F9E,
        accent: 0x009DFF,
        accent_fg: 0x0A3F68,
        accent_tint_a: 0.08,
        yellow: 0xB8860B,
    };

    /// The middle theme: mid-tone neutral surfaces with light ink, between [`Self::TERMINAL`]
    /// and [`Self::LIGHT`].
    ///
    /// It is a DARK palette by measurement, not by declaration — `shell` has a luma of 54.5, so
    /// [`Self::is_light`] answers `false` and every consumer that branches on it (`MoonTone`,
    /// `theme_colors`, a host's own logo and chart-colour picks) takes the dark arm with no new
    /// code. That is the whole reason this ships as a palette rather than a third `ThemeMode`.
    ///
    /// Surfaces sit at HSL-L 21.8–29.8%, which is 5.4× `TERMINAL`'s relative luminance — visibly
    /// softer than the near-black dark theme while staying unmistakably dark. Lighter was tried
    /// and does not work: at a shell of HSL-L 31.6% even `text` falls under 4.5:1 on the matching
    /// `panel_high`, and any conforming `text_muted` would then have to be LIGHTER than `text`,
    /// erasing the muted/normal distinction the palette exists to express.
    ///
    /// `text_muted` is deliberately NOT the dark palette's `0x7D7669`: that ink measures 3.03:1
    /// here and is unreadable. Lifting it is the fix — a mid-tone surface needs its own muted
    /// ink, never a third colour table.
    ///
    /// Measured with [`contrast_ratio`] against the WCAG floor of 4.5:1 — `text` 10.35 / 10.35 /
    /// 8.22 and `text_muted` 6.13 / 6.13 / 4.87 on `shell` / `window` / `panel`. Accent hues are
    /// carried over from `TERMINAL` unchanged, and `green` and `red` are lifted in lightness only,
    /// at the same hue.
    ///
    /// `red` is lifted further than it looks like it needs to be, because on the dark side it is
    /// not only a fill: `Button::danger_fg` resolves to `red` for any palette that is not light,
    /// and the outline danger button paints that ink over a transparent `shell`. A saturated red
    /// cannot reach the required luminance there at all — pure `0xFF0000` is only 0.21 — so the
    /// choice is a paler red or unreadable danger text. At `0xFA8A8C` the pairing measures
    /// 5.18 / 4.12 / 4.58 on `shell` / `panel` / `card`, which matches or beats `TERMINAL`'s own
    /// 4.71 / 4.02 / 4.36 on every one. Do not "restore the saturation" without re-measuring that
    /// button.
    pub const GRAPHITE: Self = Self {
        shell: 0x33373C,
        shell_high: 0x3B3F45,
        window: 0x33373C,
        surface: 0x373B40,
        panel: 0x41464C,
        panel_high: 0x464B52,
        chrome: 0x3B3F45,
        tabbar: 0x3B3F45,
        panel_head: 0x464B52,
        gutter: 0x2E3236,
        chart_bg: 0x373B40,
        card: 0x3B3F45,
        row_alt: 0x3B3F45,
        head_row: 0x41464C,
        border: 0x51565D,
        border_soft: 0x4C5158,
        border_card: 0x51565D,
        border_hover: 0x646A72,
        row_line: 0x4C5158,
        shadow: 0x000000,
        overlay: 0xFFFFFF,
        on_accent: 0xFFFFFF,
        text: 0xF1EEE8,
        text_soft: 0xC9C5BD,
        text_dim: 0xF1EEE8,
        text_muted: 0xBDB9B1,
        text_faint: 0xA8A49C,
        table_head: 0x41464C,
        table_body: 0x3B3F45,
        table_selected: 0xFFB347,
        table_hover: 0x4B5057,
        green: 0x2FB673,
        green_btn: 0x1E8C5B,
        green_text: 0x2FB673,
        red: 0xFA8A8C,
        red_text: 0xFA8A8C,
        red_soft_bd: 0xFA8A8C,
        orange: 0xFF8E5A,
        amber: 0xFFB347,
        blue: 0x7FC9FF,
        accent: 0xFFB347,
        accent_fg: 0xFFCF94,
        // A touch stronger than TERMINAL's 0.11: an 11% tint disappears into a mid grey where on
        // near-black it reads clearly.
        accent_tint_a: 0.14,
        yellow: 0xFFD93D,
    };

    /// The palette of the faceted "Obsidian" theme: near-black surfaces that the
    /// [`MoonSkin::Facet`] skin lights from above, darker than [`Self::TERMINAL`].
    ///
    /// It is a DARK palette by measurement, not by declaration — `shell` has a luma of 5.9, so
    /// [`Self::is_light`] answers `false` and every consumer that branches on it takes the dark
    /// arm with no new code, exactly as [`Self::GRAPHITE`] does. What makes Obsidian look
    /// different is the skin its theme file selects, never a third colour table.
    ///
    /// The surface steps are wider apart than `TERMINAL`'s, and the skin depends on that: a
    /// facet's fill is a gradient between two palette entries, so it reads as depth only where
    /// those entries differ. `panel_high` and `panel`, the two ends of a raised control, are 11
    /// to 14 levels apart per channel here and 1 to 2 in `TERMINAL`; `shell` has about a
    /// quarter of `TERMINAL`'s relative luminance, and `gutter` stays below `panel` so a well
    /// reads as sunk. Moving those entries toward each other flattens every facet at once.
    ///
    /// Measured with [`contrast_ratio`] against the WCAG floor of 4.5:1 — `text` 15.99 / 15.99 /
    /// 13.76 and `text_muted` 5.31 / 5.31 / 4.57 on `shell` / `window` / `panel`. `text_muted`
    /// is NOT the dark palette's `0x7D7669`, which measures 3.88 on this `panel`. Even the
    /// lifted ink misses the floor on `panel_high` (3.98), the lit top of a raised facet: muted
    /// ink belongs on `panel` and below, and `text_soft` (5.91) is the quiet ink for a raised
    /// control.
    ///
    /// `green` and `red` are lighter than `TERMINAL`'s at nearly the same hue, because on a
    /// near-black surface they are inks as often as fills: `red` measures 6.80 / 5.85 / 6.12 on
    /// `shell` / `panel` / `card`, where `TERMINAL`'s `0xE5484D` would fall to 4.46 on `panel`
    /// (see `GRAPHITE` on the outline danger button). The accent hues are carried over from
    /// `TERMINAL` unchanged.
    ///
    /// [`MoonSkin::Facet`]: super::MoonSkin::Facet
    pub const OBSIDIAN: Self = Self {
        shell: 0x050608,
        shell_high: 0x0D0F12,
        window: 0x050608,
        surface: 0x0A0B0E,
        panel: 0x171A1F,
        panel_high: 0x22262D,
        chrome: 0x0D0F12,
        tabbar: 0x0D0F12,
        panel_head: 0x1A1D22,
        gutter: 0x08090B,
        chart_bg: 0x08090B,
        card: 0x13151A,
        row_alt: 0x0D0F12,
        head_row: 0x101216,
        border: 0x1F2227,
        border_soft: 0x1A1D21,
        border_card: 0x1F2227,
        border_hover: 0x3A3F47,
        row_line: 0x1A1D21,
        shadow: 0x000000,
        overlay: 0xFFFFFF,
        on_accent: 0xFFFFFF,
        text: 0xE8E4DC,
        text_soft: 0xA6A198,
        text_dim: 0xE8E4DC,
        text_muted: 0x878279,
        text_faint: 0x878279,
        table_head: 0x101216,
        table_body: 0x0D0F12,
        table_selected: 0xFFB347,
        table_hover: 0x171A1F,
        green: 0x34C07A,
        green_btn: 0x1E8C5B,
        green_text: 0x34C07A,
        red: 0xF26A69,
        red_text: 0xF26A69,
        red_soft_bd: 0xF26A69,
        orange: 0xFF8E5A,
        amber: 0xFFB347,
        blue: 0x7FC9FF,
        accent: 0xFFB347,
        accent_fg: 0xFFCF94,
        accent_tint_a: 0.11,
        yellow: 0xFFD93D,
    };

    pub fn with_legacy_defaults(mut self) -> Self {
        if self.window == 0 {
            self.window = self.shell;
        }
        if self.tabbar == 0 {
            self.tabbar = self.chrome;
        }
        if self.card == 0 {
            self.card = self.table_body;
        }
        if self.row_alt == 0 {
            self.row_alt = self.chrome;
        }
        if self.head_row == 0 {
            self.head_row = self.table_head;
        }
        if self.border_soft == 0 {
            self.border_soft = self.border;
        }
        if self.border_card == 0 {
            self.border_card = self.border;
        }
        if self.row_line == 0 {
            self.row_line = self.border;
        }
        if self.text_dim == 0 {
            self.text_dim = self.text;
        }
        if self.text_faint == 0 {
            self.text_faint = self.text_muted;
        }
        if self.green_btn == 0 {
            self.green_btn = self.green;
        }
        if self.green_text == 0 {
            self.green_text = self.green;
        }
        if self.red_text == 0 {
            self.red_text = self.red;
        }
        if self.red_soft_bd == 0 {
            self.red_soft_bd = self.red;
        }
        self
    }

    pub fn active(cx: &App) -> Self {
        super::theme::MoonTheme::global(cx)
            .map(|theme| theme.palette)
            .unwrap_or(Self::TERMINAL)
    }

    pub fn is_light(self) -> bool {
        let r = ((self.shell >> 16) & 0xFF) as f32;
        let g = ((self.shell >> 8) & 0xFF) as f32;
        let b = (self.shell & 0xFF) as f32;
        (0.2126 * r + 0.7152 * g + 0.0722 * b) >= 128.0
    }

    /// The ink for a row marked as selected by [`selected_background`].
    ///
    /// That fill is an accent *tint* — 11% accent fading to nothing — so this ink lands on the
    /// panel underneath, not on the accent. Do not "fix" it by measuring against the accent: a
    /// dark ink chosen for the accent is black text on a dark panel, which is every selected list,
    /// menu and dropdown row turned unreadable. When the fill really is solid, ask [`Self::ink_on`].
    ///
    /// [`selected_background`]: super::foundation::selected_background
    pub fn selected_fg(self) -> u32 {
        if self.is_light() {
            self.text
        } else {
            self.accent_fg
        }
    }

    /// The ink to print on top of a **solid** `fill`.
    ///
    /// Chosen by measured contrast rather than by "which theme is this": the dark palette's accent
    /// is a *light* orange, so the theme-shaped answer (`accent_fg`, `#FFCF94`) on a solid accent
    /// lands at 1.24:1. Candidates are the palette's own inks, so a custom palette gets the same
    /// treatment instead of the same assumption.
    ///
    /// Args:
    ///     fill: The `0xRRGGBB` background the text is painted on. Only pass an opaque fill —
    ///         a translucent one is not the colour the eye sees.
    ///
    /// Returns:
    ///     The palette ink with the highest contrast against `fill`.
    pub fn ink_on(self, fill: u32) -> u32 {
        [self.on_accent, self.shell, self.text, self.accent_fg]
            .into_iter()
            .max_by(|a, b| contrast_ratio(*a, fill).total_cmp(&contrast_ratio(*b, fill)))
            .unwrap_or(self.on_accent)
    }
}

/// WCAG 2.x relative luminance of an `0xRRGGBB` colour.
///
/// Deliberately not routed through this crate's other sRGB decode (`theme::color`'s oklab path):
/// that one uses the sRGB spec's 0.04045 knee, while WCAG 2.x specifies 0.03928. The two agree to
/// well within a rounding step for every colour in the palettes, but this function exists to answer
/// a WCAG question, so it follows the WCAG definition rather than borrowing a near-neighbour.
pub(crate) fn relative_luminance(color: u32) -> f32 {
    let channel = |shift: u32| {
        let c = ((color >> shift) & 0xFF) as f32 / 255.0;
        if c <= 0.03928 {
            c / 12.92
        } else {
            ((c + 0.055) / 1.055).powf(2.4)
        }
    };
    0.2126 * channel(16) + 0.7152 * channel(8) + 0.0722 * channel(0)
}

/// WCAG 2.x contrast ratio between two opaque `0xRRGGBB` colours, from 1.0 to 21.0.
///
/// Symmetric in its arguments — the brighter colour is found, not assumed to be either one.
pub(crate) fn contrast_ratio(a: u32, b: u32) -> f32 {
    let (la, lb) = (relative_luminance(a), relative_luminance(b));
    (la.max(lb) + 0.05) / (la.min(lb) + 0.05)
}

impl Default for MoonPalette {
    fn default() -> Self {
        Self::TERMINAL
    }
}

impl Default for MoonMetrics {
    fn default() -> Self {
        Self::TERMINAL
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum MoonTone {
    Default,
    Muted,
    Positive,
    Negative,
    Warning,
    Info,
    Danger,
    Accent,
    Notice,
}

impl MoonTone {
    pub fn color(self, palette: MoonPalette) -> u32 {
        match self {
            Self::Default => palette.text,
            Self::Muted => palette.text_soft,
            Self::Positive => {
                if palette.is_light() {
                    palette.green_text
                } else {
                    palette.green
                }
            }
            Self::Negative => {
                if palette.is_light() {
                    palette.red_text
                } else {
                    palette.orange
                }
            }
            Self::Warning => palette.amber,
            Self::Info => {
                if palette.is_light() {
                    palette.blue
                } else {
                    palette.blue
                }
            }
            Self::Danger => {
                if palette.is_light() {
                    palette.red_text
                } else {
                    palette.red
                }
            }
            Self::Accent => {
                if palette.is_light() {
                    palette.accent_fg
                } else {
                    palette.accent
                }
            }
            Self::Notice => palette.yellow,
        }
    }
}

pub fn rgba_from(rgb_hex: u32, alpha: f32) -> Hsla {
    rgba((rgb_hex << 8) | ((alpha * 255.0).round() as u32)).into()
}

pub fn rgb_from(rgb_hex: u32) -> Hsla {
    rgb(rgb_hex).into()
}

#[cfg(test)]
mod tests;
