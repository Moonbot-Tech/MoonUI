//! A notification-area ("system tray") icon that keeps the application alive with no window.
//!
//! Run it, close the window, and the process stays in the tray: a click (or "Show window")
//! opens the window again, "Quit" ends it. Every tray event is printed to stdout, and the
//! tooltip counts them, so a run can be checked without looking at the screen.
//!
//! ```sh
//! cargo run -p moon-gpui --example tray_icon
//! ```

use gpui::{
    App, Bounds, Context, QuitMode, TrayIcon, TrayIconEvent, TrayIconImage, TrayMenuItem, Window,
    WindowBounds, WindowOptions, div, prelude::*, px, rgb, size,
};
use gpui_platform::application;

/// What the example keeps between tray events: the menu's check box and an event count.
struct TrayDemo {
    image: TrayIconImage,
    muted: bool,
    events: usize,
}

impl gpui::Global for TrayDemo {}

impl TrayDemo {
    /// The icon as it should look now; called after every change and handed to the platform.
    fn icon(&self) -> TrayIcon {
        TrayIcon::new(format!("Tray demo — {} event(s)", self.events))
            .image(self.image.clone())
            .menu([
                TrayMenuItem::action("show", "Show window"),
                TrayMenuItem::action("mute", "Mute & hide alerts").checked(self.muted),
                TrayMenuItem::action("never", "Unavailable action").disabled(true),
                TrayMenuItem::separator(),
                TrayMenuItem::action("quit", "Quit"),
            ])
    }
}

/// A 32x32 filled disc, so the example needs no image file.
fn disc_image() -> TrayIconImage {
    const SIDE: u32 = 32;
    let mut rgba = Vec::with_capacity((SIDE * SIDE * 4) as usize);
    let center = (SIDE as f32 - 1.0) / 2.0;
    for y in 0..SIDE {
        for x in 0..SIDE {
            let distance = ((x as f32 - center).powi(2) + (y as f32 - center).powi(2)).sqrt();
            // One pixel of soft edge, so the disc is not jagged.
            let alpha = (center + 0.5 - distance).clamp(0.0, 1.0);
            rgba.extend_from_slice(&[0x4c, 0x6e, 0xf5, (alpha * 255.0) as u8]);
        }
    }
    TrayIconImage::from_rgba(SIDE, SIDE, rgba).expect("the buffer matches the size")
}

struct DemoWindow;

impl Render for DemoWindow {
    fn render(&mut self, _window: &mut Window, _cx: &mut Context<Self>) -> impl IntoElement {
        div()
            .flex()
            .size_full()
            .justify_center()
            .items_center()
            .bg(rgb(0x1e1e2e))
            .text_color(rgb(0xffffff))
            .child("Close this window: the app keeps running in the notification area.")
    }
}

/// Opens the demo window unless one is already open.
fn show_window(cx: &mut App) {
    if let Some(window) = cx.windows().first() {
        window
            .update(cx, |_, window, _| window.activate_window())
            .ok();
        return;
    }
    let bounds = Bounds::centered(None, size(px(520.), px(160.)), cx);
    cx.open_window(
        WindowOptions {
            window_bounds: Some(WindowBounds::Windowed(bounds)),
            ..Default::default()
        },
        |_, cx| cx.new(|_| DemoWindow),
    )
    .expect("opening the demo window");
    cx.activate(true);
}

/// Pushes the current state to the tray.
fn refresh_tray(cx: &mut App) {
    let icon = cx.global::<TrayDemo>().icon();
    if let Err(error) = cx.set_tray_icon(Some(icon)) {
        eprintln!("tray icon unavailable: {error:#}");
    }
}

fn on_tray_event(event: &TrayIconEvent, cx: &mut App) {
    println!("tray event: {event:?}");
    cx.global_mut::<TrayDemo>().events += 1;
    match event {
        TrayIconEvent::Click | TrayIconEvent::DoubleClick => show_window(cx),
        TrayIconEvent::MenuItem(id) => match id.as_ref() {
            "show" => show_window(cx),
            "mute" => {
                let demo = cx.global_mut::<TrayDemo>();
                demo.muted = !demo.muted;
            }
            "quit" => {
                cx.set_tray_icon(None).ok();
                cx.quit();
                return;
            }
            other => println!("unexpected menu id {other:?}"),
        },
    }
    refresh_tray(cx);
}

fn main() {
    application()
        .with_quit_mode(QuitMode::Explicit)
        .run(|cx: &mut App| {
            cx.set_global(TrayDemo {
                image: disc_image(),
                muted: false,
                events: 0,
            });
            refresh_tray(cx);
            cx.on_tray_icon_event(on_tray_event).detach();

            // Never leave an invisible process behind: with no icon to come back through,
            // closing the last window quits after all.
            cx.on_window_closed(|cx, _| {
                if cx.windows().is_empty() && !cx.is_tray_icon_visible() {
                    println!("no tray icon is shown; quitting with the last window");
                    cx.quit();
                }
            })
            .detach();

            show_window(cx);
        });
}
