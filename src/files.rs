//! Workspace file discovery, `--exclude` filtering, and batch formatting I/O boundary.

mod batch;
mod discovery;

pub(crate) use batch::{FileRunOptions, RunMode, process_files};
pub(crate) use discovery::normalize_display_path;
