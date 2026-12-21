//! The share sheet of iOS, which sends the log file and the newest trace.

use std::ffi::c_void;
use std::path::PathBuf;
use std::ptr::NonNull;

use eframe::egui::Rect;
use objc2::rc::Retained;
use objc2::runtime::AnyObject;
use objc2::{MainThreadMarker, MainThreadOnly};
use objc2_core_foundation::{CGPoint, CGRect, CGSize};
use objc2_foundation::{NSArray, NSString, NSURL};
use objc2_ui_kit::{UIActivityViewController, UIViewController};

pub struct ShareSheet {
    presenter: Retained<UIViewController>,
}

impl ShareSheet {
    pub fn new(controller: NonNull<c_void>) -> Option<ShareSheet> {
        MainThreadMarker::new()?;
        // SAFETY: the window handle gives a pointer to a live view controller.
        let presenter =
            unsafe { Retained::retain(controller.cast::<UIViewController>().as_ptr()) }?;
        Some(ShareSheet { presenter })
    }

    /// Opens the share sheet with `files`. On the iPad, the sheet points at
    /// `from`, in points of the view.
    pub fn share(&self, files: &[PathBuf], from: Rect) -> bool {
        let Some(mtm) = MainThreadMarker::new() else {
            return false;
        };
        if files.is_empty() || self.presenter.presentedViewController().is_some() {
            return false;
        }
        let urls: Vec<Retained<AnyObject>> = files
            .iter()
            .map(|path| {
                let path = NSString::from_str(&path.to_string_lossy());
                Retained::into_super(Retained::into_super(NSURL::fileURLWithPath(&path)))
            })
            .collect();
        let items = NSArray::from_retained_slice(&urls);
        // SAFETY: each item is an `NSURL` of a file.
        let sheet = unsafe {
            UIActivityViewController::initWithActivityItems_applicationActivities(
                UIActivityViewController::alloc(mtm),
                &items,
                None,
            )
        };
        // On the iPad, the sheet is a popover, and a popover needs a source.
        if let (Some(popover), Some(view)) =
            (sheet.popoverPresentationController(), self.presenter.view())
        {
            popover.setSourceView(Some(&view));
            popover.setSourceRect(CGRect::new(
                CGPoint::new(from.min.x.into(), from.min.y.into()),
                CGSize::new(from.width().into(), from.height().into()),
            ));
        }
        self.presenter
            .presentViewController_animated_completion(&sheet, true, None);
        true
    }
}
