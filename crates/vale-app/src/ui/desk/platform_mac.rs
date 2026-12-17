//! The window of macOS. An empty toolbar in the unified compact style gives
//! the window the larger corners of a window with a toolbar. The docks are
//! concentric with these corners.

use eframe::wgpu::rwh::{HasWindowHandle as _, RawWindowHandle};
use objc2::MainThreadMarker;
use objc2_app_kit::{NSToolbar, NSView, NSWindowToolbarStyle, NSWorkspace};

/// Gives the window an empty toolbar in the unified compact style.
pub fn install(cc: &eframe::CreationContext<'_>) {
    let Ok(handle) = cc.window_handle() else {
        return;
    };
    let RawWindowHandle::AppKit(handle) = handle.as_raw() else {
        return;
    };
    let Some(mtm) = MainThreadMarker::new() else {
        return;
    };
    // SAFETY: the handle holds a valid `NSView` while the window is open,
    // and the creation closure runs on the main thread.
    let view: &NSView = unsafe { handle.ns_view.cast().as_ref() };
    let Some(window) = view.window() else {
        return;
    };
    let toolbar = NSToolbar::new(mtm);
    window.setToolbar(Some(&toolbar));
    window.setToolbarStyle(NSWindowToolbarStyle::UnifiedCompact);
}

/// True if the system setting Reduce Motion is on.
pub fn reduce_motion() -> bool {
    NSWorkspace::sharedWorkspace().accessibilityDisplayShouldReduceMotion()
}
