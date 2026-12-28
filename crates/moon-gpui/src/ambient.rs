//! The theme layer's ambient value during window updates, draws and subtree scopes.

use crate::{App, Pixels, Window, WindowId};
use std::{any::Any, rc::Rc};

#[cfg(test)]
mod tests;

/// A shared theme snapshot whose concrete type belongs to the component layer.
pub(crate) type AmbientValue = Rc<dyn Any>;

/// A scoped registration retains both the theme and the unit used for rem coordinates.
pub(crate) struct CapturedScope {
    value: AmbientValue,
    rem: Pixels,
}

impl CapturedScope {
    /// Enter both parts of the registration context, including during platform input.
    pub(crate) fn run<R>(
        &self,
        window: &mut Window,
        cx: &mut App,
        f: impl FnOnce(&mut Window, &mut App) -> R,
    ) -> R {
        window.with_ambient(self.value.clone(), cx, |window, cx| {
            window.with_rem_override(self.rem, |window| f(window, cx))
        })
    }
}

/// Updates follow writes, but a draw owns its snapshot through focus delivery.
struct AmbientFrame {
    window: Option<WindowId>,
    drawing: bool,
    value: Option<AmbientValue>,
}

/// Nested updates must retain the identity of each suspended window.
#[derive(Default)]
pub(crate) struct AmbientFrames(Vec<AmbientFrame>);

impl AmbientFrames {
    /// Update suspended frames too, since an inner callback can still hold the outer window.
    pub(crate) fn set_window(&mut self, id: WindowId, value: Option<AmbientValue>) {
        for frame in self
            .0
            .iter_mut()
            .filter(|frame| frame.window == Some(id) && !frame.drawing)
        {
            frame.value = value.clone();
        }
    }

    /// Find a running draw even below nested scopes or callbacks for another window.
    pub(crate) fn drawing(&self, id: WindowId) -> bool {
        self.draw_frame(id).is_some()
    }

    /// An empty draw snapshot must remain distinguishable from no draw.
    fn draw_frame(&self, id: WindowId) -> Option<&AmbientFrame> {
        self.0
            .iter()
            .rev()
            .find(|frame| frame.drawing && frame.window == Some(id))
    }
}

/// A cached view can reuse its drawing only under the same retained snapshot.
pub(crate) fn same_ambient(a: &Option<AmbientValue>, b: &Option<AmbientValue>) -> bool {
    match (a, b) {
        (None, None) => true,
        (Some(a), Some(b)) => Rc::ptr_eq(a, b),
        _ => false,
    }
}

/// Restore the enclosing frame even when the callback unwinds.
struct AppGuard<'a> {
    cx: &'a mut App,
    depth: usize,
}

impl Drop for AppGuard<'_> {
    /// Keep writes to suspended windows while discarding nested frames.
    fn drop(&mut self) {
        self.cx.ambient_frames.0.truncate(self.depth);
    }
}

/// Keep the window's scope mirror in sync with the app stack across unwinds.
struct WindowGuard<'a> {
    window: &'a mut Window,
    previous: Option<AmbientValue>,
}

impl Drop for WindowGuard<'_> {
    /// Restore the previous scope for registrations made through the window alone.
    fn drop(&mut self) {
        self.window.ambient_scope = self.previous.take();
    }
}

impl App {
    /// Read the single ambient slot owned by the theme layer.
    ///
    /// The innermost scope takes precedence over the current window. App-only code and
    /// close observers have no value. Read-only window access and manually dispatching an
    /// event to an outer window from a nested update keep the caller's context.
    #[inline]
    pub fn ambient(&self) -> Option<&Rc<dyn Any>> {
        self.ambient_frames.0.last()?.value.as_ref()
    }

    /// Run a callback under a window, subtree or app frame and return its result.
    pub(crate) fn with_ambient_frame<R>(
        &mut self,
        window: Option<WindowId>,
        value: Option<AmbientValue>,
        f: impl FnOnce(&mut App) -> R,
    ) -> R {
        self.with_frame(
            AmbientFrame {
                window,
                value,
                drawing: false,
            },
            f,
        )
    }

    /// Restore the previous stack depth on return or unwind.
    fn with_frame<R>(&mut self, frame: AmbientFrame, f: impl FnOnce(&mut App) -> R) -> R {
        let depth = self.ambient_frames.0.len();
        self.ambient_frames.0.push(frame);
        let guard = AppGuard { cx: self, depth };
        f(&mut *guard.cx)
    }
}

impl Window {
    /// Read this window's own single theme-layer slot, independent of the current scope
    /// or the window being updated. Use [App::ambient] for the active snapshot.
    pub fn ambient(&self) -> Option<&Rc<dyn Any>> {
        self.ambient.as_ref()
    }

    /// Set or clear this window's single ambient slot, reserved for the theme layer.
    /// Requests no frame. Returns true if window updates see the value immediately,
    /// false if a draw in progress keeps its snapshot until that draw finishes.
    pub fn set_ambient(&mut self, value: Option<Rc<dyn Any>>, cx: &mut App) -> bool {
        self.ambient = value.clone();
        if !cx.ambient_frames.drawing(self.handle.window_id()) {
            cx.ambient_frames.set_window(self.handle.window_id(), value);
            true
        } else {
            false
        }
    }

    /// Retain the current subtree and rem size only for scoped registrations.
    pub(crate) fn capture_scope(&self) -> Option<CapturedScope> {
        self.ambient_scope.as_ref().map(|value| CapturedScope {
            value: value.clone(),
            rem: self.rem_size(),
        })
    }

    /// Temporarily override the single ambient slot owned by the theme layer for `f`.
    ///
    /// Deferred elements, tooltip drawing, layout measurements and input listeners
    /// registered here capture this scope. A tooltip builder runs in the window context,
    /// so resolve its colours when rendering the tooltip view. An enclosing cached view
    /// still needs its usual invalidation after app-wide theme changes.
    pub fn with_ambient<R>(
        &mut self,
        value: Rc<dyn Any>,
        cx: &mut App,
        f: impl FnOnce(&mut Self, &mut App) -> R,
    ) -> R {
        self.with_ambient_scope(Some(value), cx, f)
    }

    /// Re-enter a captured subtree, leaving unscoped work on its ordinary path.
    pub(crate) fn with_ambient_scope<R>(
        &mut self,
        scope: Option<AmbientValue>,
        cx: &mut App,
        f: impl FnOnce(&mut Self, &mut App) -> R,
    ) -> R {
        let Some(value) = scope else {
            return f(self, cx);
        };
        let previous = self.ambient_scope.replace(value.clone());
        let guard = WindowGuard {
            window: self,
            previous,
        };
        cx.with_ambient_frame(None, Some(value), |cx| f(&mut *guard.window, cx))
    }

    /// Sample before bounds observers and publish later writes only after the entire draw.
    pub(crate) fn with_draw_ambient<R>(
        &mut self,
        cx: &mut App,
        f: impl FnOnce(&mut Self, &mut App) -> R,
    ) -> R {
        let id = self.handle.window_id();
        let frame = AmbientFrame {
            window: Some(id),
            drawing: true,
            value: self.ambient.clone(),
        };
        let result = self.without_scope(cx, |window, cx| cx.with_frame(frame, |cx| f(window, cx)));
        cx.ambient_frames.set_window(id, self.ambient.clone());
        result
    }

    /// Synchronous dispatch uses the running draw's snapshot, including an empty one.
    pub(crate) fn with_window_ambient<R>(
        &mut self,
        cx: &mut App,
        f: impl FnOnce(&mut Self, &mut App) -> R,
    ) -> R {
        let id = self.handle.window_id();
        let value = cx
            .ambient_frames
            .draw_frame(id)
            .map_or_else(|| self.ambient.clone(), |frame| frame.value.clone());
        self.without_scope(cx, |window, cx| {
            cx.with_ambient_frame(Some(id), value, |cx| f(window, cx))
        })
    }

    /// Suspend a caller's scope and its rem stack for a draw or nested input dispatch.
    fn without_scope<R>(&mut self, cx: &mut App, f: impl FnOnce(&mut Self, &mut App) -> R) -> R {
        let previous = self.ambient_scope.take();
        if previous.is_none() {
            return f(self, cx);
        }
        let guard = WindowGuard {
            window: self,
            previous,
        };
        guard.window.without_rem_overrides(|window| f(window, cx))
    }
}
