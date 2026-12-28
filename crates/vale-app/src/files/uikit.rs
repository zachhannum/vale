//! The picks of Vale in the Files app.

use std::ffi::c_void;
use std::path::PathBuf;
use std::ptr::NonNull;

use super::{ExportQueue, FileKind, PickQueue};

/// The picker of the Files app, with the file kinds of Vale.
pub struct Picker(vale_shell::picker::Picker);

impl Picker {
    /// See [`vale_shell::picker::Picker::new`].
    pub fn new(
        controller: NonNull<c_void>,
        queue: PickQueue,
        exports: ExportQueue,
        wake: impl Fn() + Clone + 'static,
    ) -> Option<Picker> {
        vale_shell::picker::Picker::new(controller, queue, exports, wake).map(Picker)
    }

    /// Shows the files of the kind. Returns `false` if the Files app cannot
    /// show now.
    pub fn pick(&self, kind: FileKind) -> bool {
        self.0.pick(kind.apple_types())
    }

    /// See [`vale_shell::picker::Picker::export_file`].
    pub fn export_file(&self, paths: &[PathBuf]) -> bool {
        self.0.export_file(paths)
    }
}
