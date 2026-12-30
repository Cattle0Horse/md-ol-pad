//! Workspace file discovery, `--exclude` filtering, atomic writes, and batch formatting I/O.

mod atomic_write;
mod batch;
mod discovery;

pub(crate) use batch::{FileRunOptions, RunMode, process_files};
pub(crate) use discovery::normalize_display_path;
