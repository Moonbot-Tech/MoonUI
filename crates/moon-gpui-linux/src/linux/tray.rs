//! The notification-area icon on Linux: a StatusNotifierItem with its dbusmenu, served on the
//! session D-Bus by `ksni`.
//!
//! Which desktops show it: KDE Plasma, XFCE, Cinnamon, MATE, LXQt and Budgie host
//! StatusNotifierItems natively, and Ubuntu's GNOME ships the AppIndicator extension that does.
//! Stock GNOME (Fedora, Debian) has no host: the item is published, nothing draws it, and
//! [`LinuxTray::is_visible`] stays false until the user enables an AppIndicator extension —
//! then the icon appears without a restart. Panels that only speak the older XEmbed tray
//! protocol (i3bar, some window-manager bars) do not show it either.
//!
//! The D-Bus work runs off the main thread: one background task owns the `ksni` handle and
//! applies the latest desired icon; clicks travel back over a channel to a foreground task that
//! calls the platform's receiver.

use std::{
    cell::Cell,
    rc::Rc,
    sync::{
        Arc,
        atomic::{AtomicBool, Ordering},
    },
};

use futures::{StreamExt as _, channel::mpsc};
use gpui::{
    BackgroundExecutor, ForegroundExecutor, TrayIcon, TrayIconEvent, TrayIconImage, TrayMenuItem,
};
use ksni::TrayMethods as _;

/// The themed icon a host draws when the application gives no picture.
const DEFAULT_ICON_NAME: &str = "application-x-executable";

/// The slot the platform's single tray-event receiver lives in.
pub(crate) type TrayEventSlot = Rc<Cell<Option<Box<dyn FnMut(TrayIconEvent)>>>>;

/// The main-thread side of the tray: where desired icons are sent and visibility is read.
pub(crate) struct LinuxTray {
    desired_tx: mpsc::UnboundedSender<Option<TrayIcon>>,
    visible: Arc<AtomicBool>,
}

impl LinuxTray {
    /// Starts the background task that owns the D-Bus service and the foreground task that
    /// delivers clicks to `events`. The icon itself appears with the first [`Self::set`].
    pub(crate) fn new(
        background: &BackgroundExecutor,
        foreground: &ForegroundExecutor,
        events: TrayEventSlot,
    ) -> Self {
        let (desired_tx, desired_rx) = mpsc::unbounded();
        let (event_tx, mut event_rx) = mpsc::unbounded::<TrayIconEvent>();
        let visible = Arc::new(AtomicBool::new(false));

        background
            .spawn(run_service(desired_rx, event_tx, visible.clone()))
            .detach();
        foreground
            .spawn(async move {
                while let Some(event) = event_rx.next().await {
                    if let Some(mut callback) = events.take() {
                        callback(event);
                        events.set(Some(callback));
                    }
                }
            })
            .detach();

        Self {
            desired_tx,
            visible,
        }
    }

    /// Queues `icon` (or its removal) for the background task. Never blocks on D-Bus, so the
    /// visibility follows a round trip later.
    pub(crate) fn set(&self, icon: Option<TrayIcon>) {
        if self.desired_tx.unbounded_send(icon).is_err() {
            log::error!("tray icon service is gone; the icon cannot be changed");
        }
    }

    /// Whether a StatusNotifierWatcher has the item registered right now.
    pub(crate) fn is_visible(&self) -> bool {
        self.visible.load(Ordering::Acquire)
    }
}

/// Owns the `ksni` service for the life of the platform and applies each desired state,
/// coalescing a burst of updates into the latest one.
async fn run_service(
    mut desired_rx: mpsc::UnboundedReceiver<Option<TrayIcon>>,
    event_tx: mpsc::UnboundedSender<TrayIconEvent>,
    visible: Arc<AtomicBool>,
) {
    let mut handle: Option<ksni::Handle<SniModel>> = None;
    while let Some(mut next) = desired_rx.next().await {
        while let Ok(newer) = desired_rx.try_recv() {
            next = newer;
        }
        let Some(icon) = next else {
            if let Some(handle) = handle.take() {
                handle.shutdown().await;
            }
            visible.store(false, Ordering::Release);
            continue;
        };
        if let Some(live) = handle.as_ref().filter(|handle| !handle.is_closed()) {
            live.update(|model| model.apply(icon)).await;
            continue;
        }

        let mut model = SniModel {
            icon: TrayIcon::default(),
            pixmap: Vec::new(),
            events: event_tx.clone(),
            visible: visible.clone(),
        };
        model.apply(icon);
        // Optimistic: `watcher_offline` clears it during the spawn when no watcher answers.
        visible.store(true, Ordering::Release);
        // `assume_sni_available`: with no StatusNotifierWatcher (stock GNOME, or a desktop
        // still starting) the service keeps running and registers once a watcher appears,
        // instead of failing for good. Any other failure (no session bus, a watcher that does
        // not answer) leaves `handle` empty, so the next desired icon starts a new attempt.
        match model.assume_sni_available(true).spawn().await {
            Ok(spawned) => handle = Some(spawned),
            Err(error) => {
                visible.store(false, Ordering::Release);
                log::error!("tray icon: cannot start the StatusNotifierItem service: {error}");
            }
        }
    }
    if let Some(handle) = handle {
        handle.shutdown().await;
    }
}

/// What the StatusNotifierItem shows; lives inside the `ksni` service.
struct SniModel {
    icon: TrayIcon,
    /// `icon.image` converted once to the ARGB32 the protocol carries.
    pixmap: Vec<ksni::Icon>,
    events: mpsc::UnboundedSender<TrayIconEvent>,
    visible: Arc<AtomicBool>,
}

impl SniModel {
    /// Takes a new desired icon, converting the picture only when it changed.
    fn apply(&mut self, icon: TrayIcon) {
        if icon.image != self.icon.image {
            self.pixmap = icon.image.iter().map(to_sni_icon).collect();
        }
        self.icon = icon;
    }

    fn send(&self, event: TrayIconEvent) {
        // The receiver lives as long as the platform; a send after it is gone has no one to
        // tell.
        let _ = self.events.unbounded_send(event);
    }
}

impl ksni::Tray for SniModel {
    fn id(&self) -> String {
        // Stable across sessions, as the specification asks: hosts key saved placement on it.
        std::env::current_exe()
            .ok()
            .and_then(|path| {
                path.file_stem()
                    .map(|stem| stem.to_string_lossy().into_owned())
            })
            .unwrap_or_else(|| "moon-gpui-app".to_owned())
    }

    fn title(&self) -> String {
        self.icon.tooltip.to_string()
    }

    fn icon_name(&self) -> String {
        if self.pixmap.is_empty() {
            DEFAULT_ICON_NAME.to_owned()
        } else {
            String::new()
        }
    }

    fn icon_pixmap(&self) -> Vec<ksni::Icon> {
        self.pixmap.clone()
    }

    fn tool_tip(&self) -> ksni::ToolTip {
        ksni::ToolTip {
            title: self.icon.tooltip.to_string(),
            ..Default::default()
        }
    }

    fn activate(&mut self, _x: i32, _y: i32) {
        self.send(TrayIconEvent::Click);
    }

    fn menu(&self) -> Vec<ksni::MenuItem<Self>> {
        self.icon.menu.iter().map(to_sni_menu_item).collect()
    }

    fn watcher_online(&self) {
        self.visible.store(true, Ordering::Release);
    }

    fn watcher_offline(&self, reason: ksni::OfflineReason) -> bool {
        self.visible.store(false, Ordering::Release);
        log::warn!(
            "tray icon: no StatusNotifierItem host ({reason:?}); the icon appears once one starts"
        );
        // Keep the service: a host that starts later (an extension being enabled, a panel
        // restarting) picks the item up.
        true
    }
}

/// One menu line in `ksni`'s terms; a pick is sent back as [`TrayIconEvent::MenuItem`].
fn to_sni_menu_item(item: &TrayMenuItem) -> ksni::MenuItem<SniModel> {
    let TrayMenuItem::Action {
        id,
        label,
        enabled,
        checked,
    } = item
    else {
        return ksni::MenuItem::Separator;
    };
    let label = escape_menu_label(label);
    let pick = {
        let id = id.clone();
        move |model: &mut SniModel| model.send(TrayIconEvent::MenuItem(id.clone()))
    };
    match checked {
        Some(checked) => ksni::menu::CheckmarkItem {
            label,
            enabled: *enabled,
            checked: *checked,
            activate: Box::new(pick),
            ..Default::default()
        }
        .into(),
        None => ksni::menu::StandardItem {
            label,
            enabled: *enabled,
            activate: Box::new(pick),
            ..Default::default()
        }
        .into(),
    }
}

/// A menu label shown literally: dbusmenu reads a single `_` as "underline the next letter".
fn escape_menu_label(label: &str) -> String {
    label.replace('_', "__")
}

/// The picture as a StatusNotifierItem pixmap: ARGB32 in network byte order.
fn to_sni_icon(image: &TrayIconImage) -> ksni::Icon {
    ksni::Icon {
        width: image.width() as i32,
        height: image.height() as i32,
        data: rgba_to_argb(image.rgba()),
    }
}

/// RGBA bytes to ARGB bytes, pixel by pixel.
fn rgba_to_argb(rgba: &[u8]) -> Vec<u8> {
    rgba.chunks_exact(4)
        .flat_map(|pixel| [pixel[3], pixel[0], pixel[1], pixel[2]])
        .collect()
}

#[cfg(test)]
mod tests;
