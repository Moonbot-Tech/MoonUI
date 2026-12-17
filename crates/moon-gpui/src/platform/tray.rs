//! The notification-area ("system tray") icon an application can keep while it runs.
//!
//! These are plain descriptions: the application builds a [`TrayIcon`] and hands it to
//! [`App::set_tray_icon`](crate::App::set_tray_icon); each platform backend turns it into the
//! native icon (Windows `Shell_NotifyIcon`, Linux StatusNotifierItem over D-Bus). Clicks and menu
//! picks come back as [`TrayIconEvent`]s through
//! [`App::on_tray_icon_event`](crate::App::on_tray_icon_event).
//!
//! A tray icon is what lets an application keep running with no window open, so pair it with
//! [`QuitMode::Explicit`](crate::QuitMode::Explicit): otherwise closing the last window still
//! quits on Windows and Linux.

use std::{fmt, sync::Arc};

use anyhow::{Result, anyhow, ensure};

use crate::SharedString;

/// What the notification-area icon shows: an image, a hover text and a right-click menu.
///
/// Calling [`App::set_tray_icon`](crate::App::set_tray_icon) again with a changed value updates
/// the icon in place; the platform keeps a single icon per application.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct TrayIcon {
    /// The hover text. Windows shows at most 127 UTF-16 code units of it and cuts the rest.
    pub tooltip: SharedString,
    /// The picture. `None` uses the platform default: the executable's own icon resource on
    /// Windows, the themed `application-x-executable` icon on Linux.
    pub image: Option<TrayIconImage>,
    /// The context menu, top to bottom. An empty menu opens nothing on right click.
    pub menu: Vec<TrayMenuItem>,
}

impl TrayIcon {
    /// An icon with the given hover text, the platform's default picture and no menu.
    pub fn new(tooltip: impl Into<SharedString>) -> Self {
        Self {
            tooltip: tooltip.into(),
            ..Self::default()
        }
    }

    /// Replaces the picture.
    pub fn image(mut self, image: TrayIconImage) -> Self {
        self.image = Some(image);
        self
    }

    /// Replaces the context menu.
    pub fn menu(mut self, items: impl IntoIterator<Item = TrayMenuItem>) -> Self {
        self.menu = items.into_iter().collect();
        self
    }
}

/// An RGBA picture for the tray, straight (not premultiplied) alpha, rows top to bottom.
/// Make it square: Windows scales it to the small-icon square and would stretch any other
/// shape; Linux hosts receive it as is.
///
/// The pixels sit behind an `Arc`, so cloning one and passing the same image on every update
/// is cheap, and a backend can tell by comparison that the picture did not change.
#[derive(Clone, PartialEq, Eq)]
pub struct TrayIconImage {
    width: u32,
    height: u32,
    rgba: Arc<[u8]>,
}

impl TrayIconImage {
    /// Wraps raw RGBA pixels.
    ///
    /// # Errors
    /// When either side is zero or `rgba` is not exactly `width * height * 4` bytes long.
    pub fn from_rgba(width: u32, height: u32, rgba: impl Into<Arc<[u8]>>) -> Result<Self> {
        let rgba = rgba.into();
        ensure!(width > 0 && height > 0, "tray icon image is empty");
        let expected = (width as usize)
            .checked_mul(height as usize)
            .and_then(|pixels| pixels.checked_mul(4))
            .ok_or_else(|| anyhow!("tray icon image {width}x{height} is too large"))?;
        ensure!(
            rgba.len() == expected,
            "tray icon image {width}x{height} needs {expected} RGBA bytes, got {}",
            rgba.len()
        );
        Ok(Self {
            width,
            height,
            rgba,
        })
    }

    /// Decodes an encoded picture (PNG, ICO, BMP, ... — whatever the `image` crate reads).
    ///
    /// # Errors
    /// When the bytes are not a picture the decoder understands.
    pub fn from_bytes(bytes: &[u8]) -> Result<Self> {
        let decoded = image::load_from_memory(bytes)?.into_rgba8();
        let (width, height) = decoded.dimensions();
        Self::from_rgba(width, height, decoded.into_raw())
    }

    /// Width in pixels.
    pub fn width(&self) -> u32 {
        self.width
    }

    /// Height in pixels.
    pub fn height(&self) -> u32 {
        self.height
    }

    /// The pixels, four bytes (R, G, B, A) each, rows top to bottom.
    pub fn rgba(&self) -> &[u8] {
        &self.rgba
    }
}

impl fmt::Debug for TrayIconImage {
    /// Prints the size only: the pixel bytes would drown any log line.
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("TrayIconImage")
            .field("width", &self.width)
            .field("height", &self.height)
            .finish_non_exhaustive()
    }
}

/// One line of the tray's context menu.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum TrayMenuItem {
    /// A clickable line. Picking it sends [`TrayIconEvent::MenuItem`] with `id`.
    Action {
        /// What the application gets back when this line is picked.
        id: SharedString,
        /// The text shown. It is displayed literally: `&` on Windows and `_` on Linux are
        /// escaped, so neither turns into a keyboard mnemonic.
        label: SharedString,
        /// A disabled line is shown greyed out and cannot be picked.
        enabled: bool,
        /// `Some` draws a check box in the given state; `None` draws none.
        checked: Option<bool>,
    },
    /// A horizontal divider.
    Separator,
}

impl TrayMenuItem {
    /// An enabled line without a check box.
    pub fn action(id: impl Into<SharedString>, label: impl Into<SharedString>) -> Self {
        Self::Action {
            id: id.into(),
            label: label.into(),
            enabled: true,
            checked: None,
        }
    }

    /// A divider line.
    pub fn separator() -> Self {
        Self::Separator
    }

    /// Greys the line out when `disabled` is true. Has no effect on a separator.
    pub fn disabled(mut self, disabled: bool) -> Self {
        if let Self::Action { enabled, .. } = &mut self {
            *enabled = !disabled;
        }
        self
    }

    /// Draws a check box in the given state. Has no effect on a separator.
    pub fn checked(mut self, state: bool) -> Self {
        if let Self::Action { checked, .. } = &mut self {
            *checked = Some(state);
        }
        self
    }
}

/// What the user did with the tray icon.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum TrayIconEvent {
    /// The icon was clicked with the primary button (or chosen with the keyboard on Windows).
    /// A double click on Windows also sends a `Click` before its [`Self::DoubleClick`].
    Click,
    /// The icon was double-clicked. Windows only: a StatusNotifierItem host on Linux reports
    /// single activations alone.
    DoubleClick,
    /// A menu line was picked; carries its [`TrayMenuItem::Action`] `id`.
    MenuItem(SharedString),
}

#[cfg(test)]
mod tests;
