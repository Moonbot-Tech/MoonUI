# MoonUI Patch Queue

MoonUI is maintained as a Git patch stack, not as a repeatedly overwritten
generated tree.

## Branches

- `upstream-clean`: clean standalone GPUI extraction from a fixed Zed revision.
- `master`: MoonUI product branch, rebased on top of `upstream-clean`.

## Current Upstream Base

- Zed commit: `84b753cb51441f104fc35b540b9fe77a409f4529`
- Local source used for the extraction: `R:\test\_zed_gpui_base_84b753`

Regeneration command:

```powershell
cargo xtask transform --zed-tag v0.0.0 --zed-path R:\test\_zed_gpui_base_84b753 --output crates
```

The generated crates use path dependencies by default; `--versioned-deps`
switches them to version dependencies for publish-style output.

## Patch Layers On `master`

0. Standalone extraction hygiene on `upstream-clean`:
   - `xtask` materializes Apache license files instead of preserving symlinks
     or Windows text pointers such as `../../LICENSE`.
   - Root `LICENSE` is canonical Apache-2.0 text.
   - Every Apache crate has a real `LICENSE-APACHE` file. No pointer files,
     no symlink-only licenses, no BOM-only Windows artifacts.

1. Moon GPUI runtime patches:
   - Window and subtree themes: restore the `ambient` module in `gpui.rs` with
     `App::ambient`, `Window::{ambient, set_ambient, with_ambient}`, `with_ambient_frame`,
     `with_window_ambient`, `with_draw_ambient`, `with_ambient_scope`, `AmbientFrames::set_window`, the
     `AppGuard` and `WindowGuard` drop implementations and `same_ambient`. Keep the
     `App::new_app` frame stack, `open_window` builder frame and first-draw window
     attribution, closed-window handling in `apply_entity_created_effect`,
     `update_window_id` frame and `trail` close-observer isolation.
     Keep `Window::new`'s `ambient` and `ambient_scope`, the `draw` snapshot around
     `draw_frame`, and `Window::set_ambient_with_geometry` with `PendingGeometry`,
     `set_content_zoom_next_frame`, `set_content_zoom` and `content_zoom_changes`.
     Keep rem and zoom together across bounds observers and repeated requests.
     Retain `CapturedScope` and the rem guards for registered listeners, including
     `PlatformInputHandler` and `RegisteredInput` in `platform.rs`. Suspend the
     caller's scope in `dispatch_event` and `dispatch_keystroke`.
     Preserve scope capture in `defer_draw`, `set_tooltip`
     and `reuse_prepaint`, including rem and inherited text in
     `prepaint_deferred_draws`, `paint_deferred_draws`, `prepaint_tooltip` and
     `draw_roots` via `with_tooltip_scope` and `with_overlay_scope`. Restore
     `request_measured_layout`, `on_a11y_action`, `dispatch_action_on_node`,
     `on_mouse_event`, `on_key_event`, `on_modifiers_changed`, `on_action`,
     `on_action_when` and `scoped_listener` together with the `ViewCacheKey`
     identity check in `AnyView::prepaint` on every re-sync. Preserve the test-only
     `TestAppContext::frame_request_count` accessor for idle-window checks.
   - `gpu_canvas`
   - `GpuCanvasDriver::frame() -> Skip | RequestPresent`
   - raw GPU hooks for DirectX, Metal, and wgpu
   - retained GPU canvas prepare/draw integration
   - visible-canvas pacing hooks where the platform needs them
   - Windows per-window frame-clock gating (`moon-gpui-windows/src/frame_clock.rs`):
     vsync posts only when a window has a reason to draw and no post is pending.
     UI invalidation and next-frame callbacks request frames through
     `PlatformFrameRequester`; GPU canvases and Direct Manipulation keep sticky
     reasons. Preserve the requester wiring and the post-frame check for work
     still owed in `moon-gpui/src/window.rs` when re-syncing.
   - DirectX scene-upload retention (`directx_renderer/scene_upload.rs`): an
     already uploaded, nonzero `Scene::revision` skips scene-buffer uploads;
     failed uploads and device loss invalidate that record. A re-sync must keep
     the scene revision tracking and the renderer's upload gate together.
   - macOS Control-click policy: Zed rewrites a ctrl-left press into a right
     click unconditionally, dropping the Control flag and the click count with
     it, which makes a ctrl-left application gesture unreachable. MoonUI passes
     the press through by default and keeps the editor convention as an opt-in
     (`gpui::set_macos_control_click_as_secondary`). A re-sync will bring the
     unconditional rewrite back in `moon-gpui-macos/src/window.rs` — keep the
     call to `macos_control_click_rewrite` instead.
   - `Window::is_text_input_active`: reports whether the drawn frame installed a
     text-input handler. An application binding a bare key (Caps Lock, a lone
     modifier) needs it, because those arrive whatever has focus.
   - regular pointer tooltips require 800 ms of continuous hover, expire after
     five visible seconds, and stay suppressed until pointer re-entry; hoverable
     tooltips remain persistent while either their trigger or content is hovered.
     A mouse press on the trigger of a regular tooltip hides it, or cancels the
     pending show, and keeps it suppressed until the pointer leaves the trigger,
     even with the button still held (`TooltipTrigger` in
     `moon-gpui/src/elements/div.rs`: `check_can_show` gates showing,
     `check_is_hovered` clears the suppression). Upstream only clears the
     tooltip on press; after the release the next pointer move over the
     trigger schedules it again without the pointer leaving.
   - `UniformList::on_visible_range`: a channel for observing the item range the
     list draws. The renderer closure cannot serve as one — `measure_item` runs
     it on a single item, twice per frame, before the real range exists — so a
     consumer wired through the renderer sees a phantom one-item range. A
     re-sync drops the field, the builder and its call in `prepaint`; restore
     all three, and with them both halves of the reporting rule: an empty list
     reports `0..0`, while a list that holds rows but renders none of them
     stays silent.
   - `KeystrokeEvent::is_held`: keystroke observers and interceptors receive the
     platform's auto-repeat flag, so an app-level interceptor can spend a repeat
     before actions and element listeners see it.
   - Input modality gates auto-repeat on the pointer (`InputModalityState` in
     `window.rs`): once the mouse has moved after a key press, that key's
     repeats no longer flip the modality back to `Keyboard`. Upstream counts
     every `KeyDown`, and with the pointer moving under a held key that
     alternated a whole-window `refresh` at the repeat rate. Only where the
     backend reports `is_held` (Windows, macOS, Wayland, web) — X11 always sends
     `false`, so there every repeat still counts as a press. A re-sync restores
     the bare `last_input_modality` field and its `KeyDown(_)` arm; keep the
     state struct and its unit tests.


   - `Window::set_min_size` changes the creation-time minimum in platform logical
     pixels. Keep the coalesced draw request, the required `PlatformWindow` hook,
     normal-frame fitting and restore handling on each backend. Windows tracking
     must scale the client limit at the current DPI before adding native borders.
     The test platform covers resize notifications and calls from a bounds observer.
   - `Window::content_zoom` / `set_content_zoom`: browser-style page zoom per
     window. The `scale_factor` field holds the platform factor times the zoom,
     `viewport_size` the platform content size divided by it, both recomputed
     by `sync_platform_geometry` from `bounds_changed` and from a zoom change.
     Pointer input is divided on entry (`unzoom_input`, at the top of
     `dispatch_event` before anything reads the event: positions,
     `ScrollDelta::Pixels` and file-drop positions), and `set_client_inset`,
     `show_window_menu`, `set_traffic_light_position` and the accessibility
     click fallback multiply on the way back, as do
     `PlatformInputHandler::{bounds_for_range, selected_bounds}` while
     `character_index_for_point` divides, so every platform's IME geometry
     converts in one place. `resize`, like `bounds()`, stays in the platform's
     pixels so a saved size restores unchanged. A zoom requested while drawing
     is parked in `pending_geometry` (a `PendingGeometry`: the zoom plus, for a
     theme change, the rem size) and applied at the top of the next `draw`; a
     repeat of the parked zoom does nothing. A different immediate zoom replaces
     the parked one, keeps its rem size and rescales the tracked pointer. `GpuFrameInfo` and `GpuCanvasTextContext` carry `content_zoom`
     beside the combined `scale_factor` for a canvas that keeps device density,
     and the retained text cache key includes it. A re-sync drops the two
     fields and their init in `Window::new`, `sync_platform_geometry`,
     `content_zoom` / `set_content_zoom` / `apply_content_zoom`, `unzoom_input`
     and its call, the block in `draw`, the setters' and the a11y click's
     multiplications, the `PlatformInputHandler` conversions, the
     `content_zoom` field and parameter of `GpuFrameInfo` /
     `GpuCanvasTextContext` (forwarded by `draw_retained_text_layer`) and the
     `#[cfg(test)] mod tests;` line; restore all of them and keep
     `window/tests.rs`.
   - Presentation acceptance: `PlatformWindow::draw` returns whether the
     backend accepted the frame; `Window` keeps `needs_present` set until a
     present is accepted and records input latency only then, so a frame skipped on
     an occluded, recovering or unavailable surface stays owed. A re-sync
     restores the `()`-returning `draw` in every backend; keep the `bool`
     return through DirectX, Metal, X11, Wayland, web and the test platform.
   - `Window::request_close`: client-drawn close controls go through the same
     veto as the native close button. `on_window_should_close` stores its
     callback in the `should_close` field that `can_close` reads;
     `remove_window` stays an unconditional teardown.
   - Diagnostics: `App::set_view_render_tracking` /
     `take_view_render_counts` count actual `Render::render` calls per view
     type at the `any_view::render` dispatch point (off by default), and
     `Window::request_gpu_device_reset` drives the backend's normal
     device-recovery path through `PlatformWindow::request_gpu_device_reset`
     (Windows, X11, Wayland; `false` elsewhere).
   - Inspector maps, behind `debug_assertions`: `Window::inspector_hitboxes`
     returns every element the picking inspector registered in the last
     frame (`InspectorHitbox`), and `Window::inspector_texts` every painted
     text run (`InspectorText`), noted by `note_drawn_text` in
     `text_system/line.rs`. A frame rendered outside picking mode leaves both
     lists empty.
   - GPU and present-mode selection (`moon-gpui-wgpu/src/gpu_selection.rs`,
     re-exported as `gpui_platform::gpu_selection` on Linux and FreeBSD with the
     `wayland` or `x11` feature): before its first window an application may
     name an adapter by a stable id and/or a present mode through
     `set_gpu_selection`, and `list_gpus` lists the adapters with their ids
     without a window. An id is `pci-<address>` as the Vulkan driver reports it
     (the driver appended when two drivers serve one card), `<type>-<driver>`
     for a device without one. An explicit choice is never replaced: an unknown
     id, an adapter failing the surface test, a mode the surface lacks or one
     `MESA_VK_WSI_PRESENT_MODE` would replace calls the application's
     `on_unusable` before the first renderer is built, and is logged and
     returned as an error after it. Adapter selection in `wgpu_context.rs` logs
     one `GPU in use` line naming what chose it, plus the known GPU environment
     overrides; `WgpuRenderer` takes its mode from `resolve_present_mode` and
     hands the platform preference it was built with, not the resolved mode, to
     the renderer `recover` rebuilds. A re-sync restores the adapter loop
     without the explicit-id branch, the inline
     `preferred_present_mode … unwrap_or(Fifo)` and the
     `Some(surface_config.present_mode)` in `recover`; keep all three.
   - Wall clock on `jiff`, not `chrono` (unmaintained, RUSTSEC-2026-0543):
     `Clock::utc_now` in `moon-scheduler/src/clock.rs` returns
     `jiff::Timestamp`, and `TestClock` and `PlatformClock`
     (`moon-gpui/src/platform_scheduler.rs`) follow it; no workspace crate
     depends on `chrono`. A re-sync restores `DateTime<Utc>` in both files and
     the `chrono` dependency in both crates' `Cargo.toml`; keep `jiff`.
   - Notification-area (system tray) icon, which upstream lacks: the types in
     `moon-gpui/src/platform/tray.rs` (`TrayIcon`, `TrayIconImage`,
     `TrayMenuItem`, `TrayIconEvent`), `App::set_tray_icon`,
     `App::is_tray_icon_visible` and `App::on_tray_icon_event`, over three
     `Platform` methods whose defaults mean "no tray backend" (showing an icon
     errors, it is never visible) for macOS, web and the test platforms. Windows
     (`moon-gpui-windows/src/tray.rs`) keeps a `Shell_NotifyIconW` icon on a
     hidden top-level window, re-adds it on `TaskbarCreated` and removes it at
     the end of `run`, before `ExitProcess`; Linux
     (`moon-gpui-linux/src/linux/tray.rs`) serves a StatusNotifierItem through
     `ksni` with its `async-io` feature.
     `App::new_app` queues each tray event as a foreground task instead of
     delivering it in place, because a shell notification can arrive while
     the app is borrowed. On a re-sync keep the three `Platform` methods and
     their backend implementations, the `tray_icon_event_observers` wiring in
     `App::new_app`, the tray removal in the Windows `run`, and the `ksni`
     dependency.

2. Zed bugfix candidates kept separate from `gpu_canvas` when possible:
   - Windows DPI/restore-bounds behavior
   - Windows owned windows stay maximized across an owner minimize/restore:
     Windows re-shows them with `WM_SHOWWINDOW(TRUE, SW_PARENTOPENING)`, and
     `DefWindowProc` answers with `SW_SHOWNOACTIVATE`, which drops a maximized
     window to its restore rectangle on every owner restore.
     `handle_window_visibility_changed` in `moon-gpui-windows/src/events.rs`
     shows a maximized, non-iconic window with `SW_SHOWNA` instead and returns
     0; every other show keeps the default path. A re-sync restores the
     two-argument handler without `lparam`; keep the `SW_PARENTOPENING` branch
     and the `lparam` passed from the `WM_SHOWWINDOW` arm.
   - Windows creates each window on its target monitor: Zed creates the HWND at
     `CW_USEDEFAULT`, where Windows chooses the display (the primary one in
     practice), and places it afterwards; when that display and the target
     differ in scale the `WM_DPICHANGED` that follows rescales the placement
     just applied, so every reopen on a 100% secondary beside a 125% primary
     shrank the window. `WindowsWindow::new` in
     `moon-gpui-windows/src/window.rs` converts the requested (or default)
     bounds to device pixels of the target display once, passes them to
     `CreateWindowExW`, and hands the same rectangle to
     `retrieve_window_placement`, which only widens it by the frame. A re-sync
     restores the four `CW_USEDEFAULT` arguments and the display and scale
     parameters of `retrieve_window_placement`; keep the creation at
     `initial_bounds`.
   - macOS owned windows survive a drag to another display: AppKit keeps a
     child window on its parent's Space, and with "Displays have separate
     Spaces" a child dragged onto another display was hidden, with no
     Window-menu entry to bring it back. `window_did_change_screen` in
     `moon-gpui-macos/src/window.rs` calls
     `detach_child_window_on_foreign_screen`, which drops the child link of the
     key window once it is on a display other than its owner's, lists it in the
     Window menu again and orders it front when it is no longer visible, unless
     it is miniaturized or the application is hidden; a
     child carried along by its owner's drag is not key and stays linked. A
     re-sync restores the handler without that call; keep it.
     Keep the temporary detach in `start_window_move` as well. AppKit throttles
     attached panels during a drag. Restore the link in AppKit event order unless
     the panel crossed to another display, even if it returned in the same drag.
     Look up owners in `NSApp.windows`. The ordered list omits panels, so it
     loses the link from a tool to another tool it opens.
     Minimizing an attached panel can take the whole group off screen while
     AppKit still reports the owner as visible. Keep the detach in
     `window_will_miniaturize` and restore the link in `window_did_restore`
     only if the owner still exists on the same display. Check the actual
     workspace after minimizing a tool, especially in native full screen.
   - A window move does not redraw: Zed routes the platform's moved callback
     through `Window::bounds_changed`, which refreshes unconditionally, so every
     step of a window drag rebuilt the whole element tree for an unchanged
     picture. `on_moved` in `moon-gpui/src/window.rs` calls `Window::moved`
     instead, which refreshes only when the viewport or the scale factor
     changed and still notifies the bounds observers. The resize callback keeps
     the unconditional refresh. A re-sync restores `bounds_changed` in the
     `on_moved` closure; keep the call to `moved`. On X11 `set_bounds` in
     `moon-gpui-linux/src/linux/x11/window.rs` runs exactly one callback per
     `ConfigureNotify`: the resize callback when the size changed, the moved
     callback when only the origin did. Zed fires the resize callback on every
     `ConfigureNotify`, a pure move included, so a drag there redrew on each
     step. A re-sync restores the unconditional `callbacks.resize` call ahead
     of the `!is_resize` moved call; keep the `if is_resize { … } else { … }`.
   - Linux/X11 borderless decoration fallback
   - Linux window callbacks run outside the client state borrow: the XDG
     desktop portal handlers (`WindowAppearance`, `ButtonLayout`) in
     `moon-gpui-linux/src/linux/x11/client.rs` and `wayland/client.rs` looped
     over the windows while holding the client `RefCell` mutably, and the X11
     `WM_DELETE_WINDOW` branch asked `should_close` under the same borrow.
     Those callbacks run application code and flush the effects it queued, so
     a `cx.defer` reading `cx.active_window()` panicked with "RefCell already
     mutably borrowed" on the first portal event (first launch under KDE
     Plasma). `for_each_window` in both clients looks each window up on its
     own turn. A re-sync restores the `borrow_mut()` loops and
     `WM_DELETE_WINDOW && window.should_close()`; keep `for_each_window` and
     the `drop(state)` ahead of `should_close`.
   - X11 displays are RandR monitors: Zed reports one display per X screen —
     the root window, origin (0,0), spanning every monitor — so an application
     that sizes a window as a share of "the display" opened it across two
     monitors (2880 px wide on two 1920 px screens side by side). `X11Displays`
     in `moon-gpui-linux/src/linux/x11/display.rs` lists the active RandR
     monitors of each screen with their own origin and size, the client
     refreshes it on RandR notify events, and a window picks its display from
     it in `set_bounds` and `displays_changed`. A `DisplayId` now carries the X
     screen index and the monitor's name atom (`display/geometry.rs`): read the
     screen index through `X11Display::screen_index_of`, never by casting the
     id. The whole-screen display remains for a server that cannot list
     monitors. A re-sync restores `X11Display::new` in `displays()`,
     `primary_display()`, `display()` and `X11WindowState::new`, and the cast
     of the display id to a screen index; keep the list.
   - X11 scale factor defaults to 1 when the desktop sets none: Zed falls back
     from a missing `Xft.dpi` to a factor computed from the primary monitor's
     physical size. A desktop that sets no DPI runs at 100%, so that guess
     drew the application 1.5 times the size of everything around it on a
     dense laptop panel, external monitor included. `get_scale_factor` in
     `moon-gpui-linux/src/linux/x11/client.rs` now returns 1 there, ignores an
     `Xft.dpi` that gives no usable factor, and keeps the computation behind
     `GPUI_X11_SCALE_FACTOR=randr`. A re-sync restores the
     `get_randr_scale_factor` call after the `Xft.dpi` branch; keep it out.
   - X11 resize runs at the pace the window draws: Zed writes the
     `_NET_WM_SYNC_REQUEST` counter inside `set_bounds`, as soon as the
     ConfigureNotify arrives. The protocol asks for the write after the
     repaint; written before it, the window manager sends the next size at
     once, the frame being drawn is for a size the window no longer has and
     is dropped, and the window shows nothing until the pointer rests.
     `set_bounds` in `moon-gpui-linux/src/linux/x11/window.rs` now only parks
     the number in `sync_answer_due`; `answer_sync_request` writes it after
     the frame clock's turn in `refresh`, and the client calls it directly for
     a window whose frame clock is stopped (`ConfigureNotify` arm and
     `update_refresh_loop` in `client.rs`). Along with it: `process_x11_events`
     applies only the newest ConfigureNotify of a window per batch
     (`x11/coalesce.rs`), a resize asks the server for the extent and the root
     origin in one round trip and stores that origin, and the counter write no
     longer waits for a reply. A window whose batch dropped a size other than
     the kept, server-generated one is marked (`changed_within`,
     `note_resized_in_batch`), so a resize that ends back on the stored size
     still asks for the origin instead of storing the event's frame-relative
     one as a move. `x11/resize_diag.rs` logs one line per second during a
     resize, and `X11Window::drop` one per closed window. A re-sync
     restores the `sync::set_counter` call in `set_bounds`; keep it out, or
     every interactive resize under KWin stalls again.
   - X11 resize defers GPU surface rebuilds during a drag: a rebuild waits for the
     GPU to go idle and replaces the swapchain, and on a hybrid machine whose
     external monitor hangs off a second GPU (reverse PRIME) that stalled the
     whole X server for seconds on many sizes of a drag. `set_bounds` in
     `moon-gpui-linux/src/linux/x11/window.rs` rebuilds the surface only for the
     first size of a burst; a size arriving within `SETTLE` (150 ms,
     `x11/surface_pacing.rs`) of the previous one being handled is only noted
     with `WgpuRenderer::defer_drawable_size`, and a move keeps a deferred size
     deferred. `refresh` asks `apply_deferred_surface_size` before each frame,
     which rebuilds once the sizes have stopped for `SETTLE` and makes that
     frame present; the client forces it for a window whose frame clock is
     stopped (`ConfigureNotify` arm in `client.rs`). While a size is deferred,
     `wgpu_renderer.rs` presents a `Suboptimal` frame as it is, rebuilds at the
     deferred size at once on `Lost` / `Outdated`, has `recover` build at the
     deferred size, and clamps GPU-canvas scissors to the surface. A re-sync
     restores the unconditional `update_drawable_size` in `set_bounds` and the
     reconfigure on every `Suboptimal` frame; keep `surface_pacing.rs`, the
     renderer's deferred size and its three methods, and their calls in
     `refresh`, `draw` and the client.
   - These are useful upstream fixes on their own. Do not hide them inside
     feature work when preparing Zed pull requests.

3. Moon UI components:
   - `moon-ui`
   - `moon-ui-components`
   - component assets and macros

4. MoonUI-only integration:
   - GPL helper crates removed from the extraction.
   - Runtime shader/font fallbacks and component integration needed by Moonbot.

Do not mix terminal application logic into this repository.

## Update Rule

When Zed moves:

1. Update `upstream-clean` by regenerating the clean extraction from the new Zed
   revision and committing that generated result.
2. Rebase `master` onto the updated `upstream-clean`.
3. Resolve only real conflicts.
4. Run platform checks before pushing.

This is the key rule. `xtask` creates the clean base; Git carries the MoonUI
patches forward.
