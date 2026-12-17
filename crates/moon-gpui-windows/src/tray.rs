//! The notification-area icon on Windows: one `Shell_NotifyIconW` icon owned by a hidden
//! top-level window that receives its clicks.
//!
//! The window is top-level rather than message-only on purpose: Explorer announces its own
//! restart by broadcasting the registered `TaskbarCreated` message to top-level windows only,
//! and that broadcast is the one signal to add the icon back (every icon is lost with the old
//! Explorer).
//!
//! Re-entrancy: `Shell_NotifyIconW` talks to Explorer with a cross-thread `SendMessage`, and
//! while it waits, messages sent to this thread are dispatched — `TaskbarCreated` included — and
//! `TrackPopupMenuEx` runs a modal loop that dispatches GPUI's own tasks, which may call
//! `set_tray_icon`. So no `RefCell` borrow of the state is held across either call.

use std::{
    cell::{Cell, RefCell},
    rc::{Rc, Weak},
};

use anyhow::{Context as _, Result};
use gpui::{TrayIcon, TrayIconEvent, TrayIconImage, TrayMenuItem};
use gpui_util::ResultExt as _;
use windows::{
    Win32::{
        Foundation::*,
        Graphics::Gdi::*,
        System::LibraryLoader::GetModuleHandleW,
        UI::{HiDpi::*, Shell::*, WindowsAndMessaging::*},
    },
    core::*,
};

use crate::{get_window_long, set_window_long};

/// The callback message Explorer sends the tray window for every icon interaction.
const WM_TRAY_ICON: u32 = WM_APP + 1;
/// The id of our single icon within the tray window.
const TRAY_ICON_ID: u32 = 1;
/// `NIN_SELECT | NINF_KEY`: the icon was chosen with the keyboard (Enter / Space).
const NIN_KEYSELECT: u32 = NIN_SELECT | NINF_KEY;
/// The longest hover text Windows keeps: `szTip` is 128 UTF-16 units including the terminator.
const TOOLTIP_CAPACITY: usize = 128;

const TRAY_WINDOW_CLASS_NAME: PCWSTR = w!("MoonUI::TrayIcon");

/// The slot the platform's single tray-event receiver lives in, shared with the tray window.
pub(crate) type TrayEventSlot = Rc<Cell<Option<Box<dyn FnMut(TrayIconEvent)>>>>;

/// The tray window and the icon it owns. Created on the first `set_tray_icon(Some(..))` and
/// kept for the life of the platform — removing the icon leaves the window for the next one.
/// Dropping it removes the icon from the notification area and destroys the window.
pub(crate) struct WindowsTray {
    inner: Rc<TrayInner>,
}

struct TrayInner {
    hwnd: HWND,
    /// The registered id of Explorer's `TaskbarCreated` broadcast.
    taskbar_created: u32,
    /// The picture used when the application gives none, loaded once; never destroyed (shared).
    default_icon: HICON,
    state: RefCell<TrayState>,
    events: TrayEventSlot,
}

#[derive(Default)]
struct TrayState {
    /// What the application asked for last; `None` once removed.
    desired: Option<TrayIcon>,
    /// The icon handle made from `desired`'s image, which this module owns and destroys.
    owned_icon: Option<OwnedIcon>,
    /// Whether the shell currently holds our icon (an add succeeded and nothing removed it).
    added: bool,
}

/// An `HICON` created here, destroyed when dropped.
struct OwnedIcon {
    handle: HICON,
    /// The picture it was made from, to skip rebuilding it when only the text or menu changed.
    source: TrayIconImage,
}

impl Drop for OwnedIcon {
    fn drop(&mut self) {
        unsafe { DestroyIcon(self.handle) }.log_err();
    }
}

impl WindowsTray {
    /// Creates the hidden tray window. The icon itself is shown by [`Self::set`].
    pub(crate) fn new(events: TrayEventSlot) -> Result<Self> {
        register_tray_window_class();
        let module = unsafe { GetModuleHandleW(None) }.context("getting the module handle")?;
        let hwnd = unsafe {
            CreateWindowExW(
                WINDOW_EX_STYLE(0),
                TRAY_WINDOW_CLASS_NAME,
                None,
                WINDOW_STYLE(0),
                0,
                0,
                0,
                0,
                None,
                None,
                Some(module.into()),
                None,
            )
        }
        .context("creating the tray icon window")?;
        let taskbar_created = unsafe { RegisterWindowMessageW(w!("TaskbarCreated")) };
        // An elevated process does not receive the broadcast from the unelevated Explorer
        // unless it lets it through (User Interface Privilege Isolation); see the
        // `TaskbarCreated` notes under `Shell_NotifyIcon` in the Win32 docs.
        if taskbar_created != 0 {
            unsafe { ChangeWindowMessageFilterEx(hwnd, taskbar_created, MSGFLT_ALLOW, None) }
                .log_err();
        }
        let inner = Rc::new(TrayInner {
            hwnd,
            taskbar_created,
            default_icon: load_default_icon(module.into()),
            state: RefCell::new(TrayState::default()),
            events,
        });
        let weak = Box::new(Rc::downgrade(&inner));
        unsafe { set_window_long(hwnd, GWLP_USERDATA, Box::into_raw(weak) as isize) };
        Ok(Self { inner })
    }

    /// Shows `icon`, updates the shown one in place, or removes it with `None`.
    ///
    /// A shell that refuses the icon (Explorer not running yet) is not an error: the icon is
    /// kept as desired and added when Explorer broadcasts `TaskbarCreated`.
    pub(crate) fn set(&self, icon: Option<TrayIcon>) -> Result<()> {
        self.inner.set(icon)
    }

    /// Whether the shell holds the icon right now.
    pub(crate) fn is_visible(&self) -> bool {
        self.inner.state.borrow().added
    }
}

impl Drop for WindowsTray {
    fn drop(&mut self) {
        // Removes the icon at once; left to the shell, a dead process's icon lingers until the
        // pointer passes over it.
        self.inner.set(None).log_err();
        unsafe { DestroyWindow(self.inner.hwnd) }.log_err();
    }
}

impl TrayInner {
    fn set(&self, icon: Option<TrayIcon>) -> Result<()> {
        let Some(icon) = icon else {
            let (was_added, old_icon) = {
                let mut state = self.state.borrow_mut();
                state.desired = None;
                (std::mem::take(&mut state.added), state.owned_icon.take())
            };
            if was_added {
                let data = self.notify_data(None, "");
                // Failing to delete leaves nothing to undo: the shell drops the icon of a
                // destroyed window on its own once the pointer passes over it.
                if !unsafe { Shell_NotifyIconW(NIM_DELETE, &data) }.as_bool() {
                    log::warn!("Shell_NotifyIconW(NIM_DELETE) failed");
                }
            }
            drop(old_icon);
            return Ok(());
        };

        // Build the new picture before touching the shell, so a failure leaves the old icon up.
        let reuse = self
            .state
            .borrow()
            .owned_icon
            .as_ref()
            .is_some_and(|owned| Some(&owned.source) == icon.image.as_ref());
        let new_icon = match (&icon.image, reuse) {
            (Some(image), false) => Some(OwnedIcon {
                handle: create_icon(image)?,
                source: image.clone(),
            }),
            _ => None,
        };
        let old_icon = {
            let mut state = self.state.borrow_mut();
            let old_icon = match (&icon.image, new_icon) {
                (Some(_), Some(new_icon)) => state.owned_icon.replace(new_icon),
                (Some(_), None) => None,
                (None, _) => state.owned_icon.take(),
            };
            state.desired = Some(icon);
            old_icon
        };
        self.push_to_shell();
        // Only now that the shell shows the new picture is the old handle safe to destroy.
        drop(old_icon);
        Ok(())
    }

    /// Sends the desired icon to the shell: a modify when it already holds one, an add
    /// otherwise, and an add again when a modify finds the icon gone.
    fn push_to_shell(&self) {
        let (tooltip, was_added, handle) = {
            let state = self.state.borrow();
            let Some(desired) = state.desired.as_ref() else {
                return;
            };
            let handle = state
                .owned_icon
                .as_ref()
                .map_or(self.default_icon, |owned| owned.handle);
            (desired.tooltip.clone(), state.added, handle)
        };
        let data = self.notify_data(Some(handle), &tooltip);
        let modify = || unsafe { Shell_NotifyIconW(NIM_MODIFY, &data) }.as_bool();
        let added = if was_added && modify() {
            true
        } else if unsafe { Shell_NotifyIconW(NIM_ADD, &data) }.as_bool() {
            let mut versioned = data;
            versioned.Anonymous.uVersion = NOTIFYICON_VERSION_4;
            if !unsafe { Shell_NotifyIconW(NIM_SETVERSION, &versioned) }.as_bool() {
                log::warn!("Shell_NotifyIconW(NIM_SETVERSION) failed");
            }
            true
        } else if !was_added && modify() {
            // The shell still had it: Windows 10+ also broadcasts `TaskbarCreated` when the
            // primary display's DPI changes, and then keeps every icon, so the add above is
            // refused as a duplicate (OpenJDK JDK-8286838; wxWidgets does the same fallback).
            true
        } else {
            log::warn!(
                "Shell_NotifyIconW could not add the tray icon; it is added when Explorer starts"
            );
            false
        };
        self.state.borrow_mut().added = added;
    }

    /// The `NOTIFYICONDATAW` naming our icon, with the picture and text when `icon` is given.
    fn notify_data(&self, icon: Option<HICON>, tooltip: &str) -> NOTIFYICONDATAW {
        let mut data = NOTIFYICONDATAW {
            cbSize: std::mem::size_of::<NOTIFYICONDATAW>() as u32,
            hWnd: self.hwnd,
            uID: TRAY_ICON_ID,
            ..Default::default()
        };
        if let Some(icon) = icon {
            data.uFlags = NIF_MESSAGE | NIF_ICON | NIF_TIP | NIF_SHOWTIP;
            data.uCallbackMessage = WM_TRAY_ICON;
            data.hIcon = icon;
            data.szTip = tooltip_utf16(tooltip);
        }
        data
    }

    /// Handles one message of the tray window; `None` lets `DefWindowProcW` have it.
    fn handle_msg(&self, msg: u32, wparam: WPARAM, lparam: LPARAM) -> Option<LRESULT> {
        if msg == self.taskbar_created && self.taskbar_created != 0 {
            // A new Explorer starts with an empty tray: whatever we had is gone.
            self.state.borrow_mut().added = false;
            self.push_to_shell();
            return Some(LRESULT(0));
        }
        if msg != WM_TRAY_ICON {
            return None;
        }
        // NOTIFYICON_VERSION_4: the event is the low word of lParam, the anchor point is wParam.
        let event = (lparam.0 & 0xFFFF) as u32;
        match event {
            NIN_SELECT | NIN_KEYSELECT => self.emit(TrayIconEvent::Click),
            WM_LBUTTONDBLCLK => self.emit(TrayIconEvent::DoubleClick),
            WM_CONTEXTMENU => {
                let x = (wparam.0 & 0xFFFF) as u16 as i16 as i32;
                let y = ((wparam.0 >> 16) & 0xFFFF) as u16 as i16 as i32;
                self.show_menu(x, y);
            }
            _ => {}
        }
        Some(LRESULT(0))
    }

    /// Opens the context menu at the given screen point and reports the pick, if any.
    fn show_menu(&self, x: i32, y: i32) {
        // A snapshot: the modal loop below may run a task that replaces the menu, and the pick
        // must resolve against the lines the user actually saw.
        let items = match self.state.borrow().desired.as_ref() {
            Some(desired) if !desired.menu.is_empty() => desired.menu.clone(),
            _ => return,
        };
        let Some(menu) = unsafe { CreatePopupMenu() }.log_err() else {
            return;
        };
        for (index, item) in items.iter().enumerate() {
            let appended = match item {
                TrayMenuItem::Separator => unsafe {
                    AppendMenuW(menu, MF_SEPARATOR, 0, PCWSTR::null())
                },
                TrayMenuItem::Action {
                    label,
                    enabled,
                    checked,
                    ..
                } => {
                    let mut flags = MF_STRING;
                    if !enabled {
                        flags |= MF_GRAYED;
                    }
                    if *checked == Some(true) {
                        flags |= MF_CHECKED;
                    }
                    let text = HSTRING::from(escape_menu_label(label));
                    // Command ids start at 1: TrackPopupMenuEx returns 0 for "nothing picked".
                    unsafe { AppendMenuW(menu, flags, index + 1, &text) }
                }
            };
            appended.log_err();
        }

        // Without the foreground the menu would not close on a click elsewhere (KB135788). A
        // refusal only costs that; the menu still opens and still reports its pick.
        let _ = unsafe { SetForegroundWindow(self.hwnd) };
        let mut flags = TPM_RETURNCMD | TPM_NONOTIFY | TPM_RIGHTBUTTON;
        flags |= if unsafe { GetSystemMetrics(SM_MENUDROPALIGNMENT) } != 0 {
            TPM_RIGHTALIGN
        } else {
            TPM_LEFTALIGN
        };
        let picked = unsafe { TrackPopupMenuEx(menu, flags.0, x, y, self.hwnd, None) }.0;
        // The second half of KB135788: lets the menu's own message loop wind down.
        unsafe { PostMessageW(Some(self.hwnd), WM_NULL, WPARAM(0), LPARAM(0)) }.log_err();
        unsafe { DestroyMenu(menu) }.log_err();

        let picked = usize::try_from(picked).unwrap_or(0);
        if let Some(TrayMenuItem::Action { id, .. }) =
            picked.checked_sub(1).and_then(|i| items.get(i))
        {
            self.emit(TrayIconEvent::MenuItem(id.clone()));
        }
    }

    /// Hands one event to the platform's receiver, if one is registered.
    fn emit(&self, event: TrayIconEvent) {
        if let Some(mut callback) = self.events.take() {
            callback(event);
            self.events.set(Some(callback));
        }
    }
}

/// The hover text as `szTip` wants it: UTF-16, at most 127 units, never ending in half a
/// surrogate pair, and NUL-terminated.
fn tooltip_utf16(text: &str) -> [u16; TOOLTIP_CAPACITY] {
    let mut out = [0u16; TOOLTIP_CAPACITY];
    let mut len = 0;
    for ch in text.chars() {
        let mut units = [0u16; 2];
        let encoded = ch.encode_utf16(&mut units);
        if len + encoded.len() > TOOLTIP_CAPACITY - 1 {
            break;
        }
        out[len..len + encoded.len()].copy_from_slice(encoded);
        len += encoded.len();
    }
    out
}

/// A menu label shown literally: Windows reads a single `&` as "underline the next letter".
fn escape_menu_label(label: &str) -> String {
    label.replace('&', "&&")
}

/// RGBA (what [`TrayIconImage`] holds) to BGRA (what a 32-bit DIB holds), alpha kept straight:
/// icons take non-premultiplied alpha.
fn rgba_to_bgra(rgba: &[u8]) -> Vec<u8> {
    rgba.chunks_exact(4)
        .flat_map(|pixel| [pixel[2], pixel[1], pixel[0], pixel[3]])
        .collect()
}

/// The side of a small icon, in pixels, at the system DPI — the size the tray draws.
fn small_icon_size() -> u32 {
    let size = unsafe { GetSystemMetricsForDpi(SM_CXSMICON, GetDpiForSystem()) };
    u32::try_from(size)
        .ok()
        .filter(|&size| size > 0)
        .unwrap_or(16)
}

/// Builds an `HICON` from the picture, scaled to the tray's small-icon size: the shell's own
/// scaling of a large icon is nearest-neighbour and visibly jagged.
fn create_icon(image: &TrayIconImage) -> Result<HICON> {
    let size = small_icon_size();
    let rgba = if (image.width(), image.height()) == (size, size) {
        image.rgba().to_vec()
    } else {
        let source =
            image::RgbaImage::from_raw(image.width(), image.height(), image.rgba().to_vec())
                .context("tray icon image size does not match its pixels")?;
        image::imageops::resize(&source, size, size, image::imageops::FilterType::Lanczos3)
            .into_raw()
    };
    let bgra = rgba_to_bgra(&rgba);

    let header = BITMAPINFOHEADER {
        biSize: std::mem::size_of::<BITMAPINFOHEADER>() as u32,
        biWidth: size as i32,
        // Negative: rows run top to bottom, as in the source.
        biHeight: -(size as i32),
        biPlanes: 1,
        biBitCount: 32,
        biCompression: BI_RGB.0,
        ..Default::default()
    };
    let info = BITMAPINFO {
        bmiHeader: header,
        ..Default::default()
    };
    let mut bits = std::ptr::null_mut();
    let color = unsafe { CreateDIBSection(None, &info, DIB_RGB_COLORS, &mut bits, None, 0) }
        .context("creating the tray icon bitmap")?;
    unsafe { std::ptr::copy_nonoverlapping(bgra.as_ptr(), bits.cast::<u8>(), bgra.len()) };
    // A zeroed AND mask: with a 32-bit colour bitmap the alpha channel decides transparency.
    // Rows of a monochrome bitmap are padded to 16 bits.
    let mask_bits = vec![0u8; (size as usize).div_ceil(16) * 2 * size as usize];
    let mask = unsafe {
        CreateBitmap(
            size as i32,
            size as i32,
            1,
            1,
            Some(mask_bits.as_ptr().cast()),
        )
    };
    let icon_info = ICONINFO {
        fIcon: TRUE,
        hbmMask: mask,
        hbmColor: color,
        ..Default::default()
    };
    let icon = unsafe { CreateIconIndirect(&icon_info) };
    // CreateIconIndirect copies both bitmaps.
    unsafe {
        let _ = DeleteObject(color.into());
        let _ = DeleteObject(mask.into());
    }
    icon.context("creating the tray icon")
}

/// The executable's own icon (resource 1, as the windows use) at small-icon size, or the stock
/// application icon when the executable carries none.
fn load_default_icon(module: HINSTANCE) -> HICON {
    let size = small_icon_size() as i32;
    let own = unsafe {
        LoadImageW(
            Some(module),
            PCWSTR(1 as _),
            IMAGE_ICON,
            size,
            size,
            LR_SHARED,
        )
    };
    match own {
        Ok(handle) => HICON(handle.0),
        Err(_) => unsafe { LoadIconW(None, IDI_APPLICATION) }.unwrap_or_default(),
    }
}

fn register_tray_window_class() {
    let class = WNDCLASSW {
        lpfnWndProc: Some(tray_window_procedure),
        lpszClassName: TRAY_WINDOW_CLASS_NAME,
        ..Default::default()
    };
    // A second registration fails with "class already exists", which is the state we want.
    unsafe { RegisterClassW(&class) };
}

unsafe extern "system" fn tray_window_procedure(
    hwnd: HWND,
    msg: u32,
    wparam: WPARAM,
    lparam: LPARAM,
) -> LRESULT {
    let ptr = unsafe { get_window_long(hwnd, GWLP_USERDATA) } as *mut Weak<TrayInner>;
    if ptr.is_null() {
        return unsafe { DefWindowProcW(hwnd, msg, wparam, lparam) };
    }
    if msg == WM_NCDESTROY {
        unsafe {
            set_window_long(hwnd, GWLP_USERDATA, 0);
            drop(Box::from_raw(ptr));
            return DefWindowProcW(hwnd, msg, wparam, lparam);
        }
    }
    let handled = unsafe { &*ptr }
        .upgrade()
        .and_then(|inner| inner.handle_msg(msg, wparam, lparam));
    handled.unwrap_or_else(|| unsafe { DefWindowProcW(hwnd, msg, wparam, lparam) })
}

#[cfg(test)]
mod tests;
