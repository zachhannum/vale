//! The shell of the app: the theme, the touch
//! widgets, and the glass cards of the pad layout, the compact layout of a
//! phone with its sheet, the dock and the Panels menu, the file picker, the
//! shader compiles on worker threads, the screenshots without a window, the
//! files of a sync service and of iCloud Drive, the memory that the system
//! gives the app, the working copy of a project, the state of the next
//! start, the regions of the screen that the system reserves, the iOS life
//! cycle, and the work in the background of iOS.

pub mod backdrop;
#[cfg(target_os = "ios")]
pub mod background;
#[cfg(target_os = "ios")]
pub mod cloud;
pub mod compact;
pub mod compile;
pub mod dock;
pub mod files;
#[cfg(not(any(target_os = "ios", target_os = "android")))]
pub mod headless;
#[cfg(target_os = "ios")]
pub mod lifecycle;
pub mod memory;
pub mod offscreen;
pub mod pad;
pub mod picker;
pub mod reserved;
pub mod resume;
pub mod workcopy;
