//! Two-phase batch file reading, parallel in-memory formatting, and atomic write-back.

use std::{
    fs, io,
    path::{Path, PathBuf},
    thread,
};

use super::{
    atomic_write::{preflight_writable, write_atomically},
    discovery::{collect_targets, is_mdx_path, normalize_display_path},
};
use crate::{FormatOptions, format::format_ordered_lists_if_changed};

/// Minimum file count before spawning worker threads via `std::thread::scope`.
const PARALLEL_THRESHOLD: usize = 4;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum RunMode {
    Check,
    Format,
}

#[derive(Debug, Clone)]
pub(crate) struct FileRunOptions {
    pub(crate) mode: RunMode,
    pub(crate) excludes: Vec<String>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct FileRunSummary {
    pub(crate) checked_count: usize,
    pub(crate) changed_files: Vec<PathBuf>,
}

impl FileRunSummary {
    #[must_use]
    pub(crate) fn has_changes(&self) -> bool {
        !self.changed_files.is_empty()
    }
}

struct PlannedChange {
    path: PathBuf,
    content: Option<String>,
}

/// Formats or checks all matched files under `cwd`.
///
/// Phase 1 reads and formats all target files in memory (in parallel when beneficial). Any read
/// or UTF-8 decoding error aborts the run before modifying any file on disk.
/// Phase 2 (in `RunMode::Format`) publishes each changed file atomically via temp-file rename.
pub(crate) fn process_files(
    cwd: &Path,
    raw_paths: &[PathBuf],
    options: &FileRunOptions,
) -> io::Result<FileRunSummary> {
    let targets = collect_targets(cwd, raw_paths, &options.excludes)?;
    let checked_count = targets.len();
    let keep_content = options.mode == RunMode::Format;

    let planned = plan_all_targets(cwd, &targets, keep_content)?;
    if options.mode == RunMode::Format {
        for item in &planned {
            preflight_writable(&item.path).map_err(|err| {
                io::Error::new(
                    err.kind(),
                    format!(
                        "failed to write `{}`: {err}",
                        normalize_display_path(cwd, &item.path)
                    ),
                )
            })?;
        }
    }

    let mut changed_files = Vec::with_capacity(planned.len());

    for item in planned {
        if let Some(updated) = item.content {
            write_atomically(&item.path, updated.as_bytes()).map_err(|err| {
                io::Error::new(
                    err.kind(),
                    format!(
                        "failed to write `{}`: {err}",
                        normalize_display_path(cwd, &item.path)
                    ),
                )
            })?;
        }
        changed_files.push(item.path);
    }

    Ok(FileRunSummary {
        checked_count,
        changed_files,
    })
}

fn plan_all_targets(
    cwd: &Path,
    targets: &[PathBuf],
    keep_content: bool,
) -> io::Result<Vec<PlannedChange>> {
    let workers = thread::available_parallelism()
        .map(std::num::NonZeroUsize::get)
        .unwrap_or(1)
        .min(targets.len());

    if targets.len() < PARALLEL_THRESHOLD || workers <= 1 {
        return plan_chunk(cwd, targets, keep_content);
    }

    let chunk_size = targets.len().div_ceil(workers);
    let results: Vec<io::Result<Vec<PlannedChange>>> = thread::scope(|scope| {
        let handles: Vec<_> = targets
            .chunks(chunk_size)
            .map(|chunk| scope.spawn(move || plan_chunk(cwd, chunk, keep_content)))
            .collect();
        handles
            .into_iter()
            .map(|handle| handle.join().expect("format worker thread must not panic"))
            .collect()
    });

    let mut combined = Vec::new();
    for part in results {
        combined.extend(part?);
    }
    Ok(combined)
}

fn plan_chunk(cwd: &Path, chunk: &[PathBuf], keep_content: bool) -> io::Result<Vec<PlannedChange>> {
    let mut changes = Vec::new();
    for path in chunk {
        let raw = fs::read_to_string(path).map_err(|err| {
            io::Error::new(
                err.kind(),
                format!(
                    "failed to read `{}`: {err}",
                    normalize_display_path(cwd, path)
                ),
            )
        })?;
        let mdx = is_mdx_path(path);
        if let Some(updated) = format_ordered_lists_if_changed(&raw, FormatOptions { mdx }) {
            changes.push(PlannedChange {
                path: path.clone(),
                content: keep_content.then_some(updated),
            });
        }
    }
    Ok(changes)
}
