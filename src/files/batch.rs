//! Batch file reading, formatting invocation, and conditional write-back.

use std::{
    fs, io,
    path::{Path, PathBuf},
};

use super::discovery::{collect_targets, is_mdx_path, normalize_display_path};
use crate::{FormatOptions, format_ordered_lists};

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

/// Formats or checks all matched files under `cwd`.
pub(crate) fn process_files(
    cwd: &Path,
    raw_paths: &[PathBuf],
    options: &FileRunOptions,
) -> io::Result<FileRunSummary> {
    let targets = collect_targets(cwd, raw_paths, &options.excludes)?;
    let mut changed_files = Vec::new();

    for path in &targets {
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
        let result = format_ordered_lists(&raw, FormatOptions { mdx });
        if !result.changed {
            continue;
        }

        changed_files.push(path.clone());
        if options.mode == RunMode::Format {
            fs::write(path, result.content).map_err(|err| {
                io::Error::new(
                    err.kind(),
                    format!(
                        "failed to write `{}`: {err}",
                        normalize_display_path(cwd, path)
                    ),
                )
            })?;
        }
    }

    Ok(FileRunSummary {
        checked_count: targets.len(),
        changed_files,
    })
}
