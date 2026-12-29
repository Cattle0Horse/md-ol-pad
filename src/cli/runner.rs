//! In-process CLI execution over injected output streams.

use std::{ffi::OsString, io::Write, path::Path};

use super::args::{ParsedAction, VERSION, parse_args};
use crate::files::{FileRunOptions, RunMode, normalize_display_path, process_files};

pub const EXIT_OK: u8 = 0;
pub const EXIT_UNFORMATTED: u8 = 1;
pub const EXIT_ERROR: u8 = 2;

/// Runs the CLI against injected output streams and working directory (directly testable in-process).
pub fn run<I, W1, W2>(args: I, cwd: &Path, mut stdout: W1, mut stderr: W2) -> u8
where
    I: IntoIterator<Item = OsString>,
    W1: Write,
    W2: Write,
{
    let config = match parse_args(args) {
        Ok(ParsedAction::Help(text)) => {
            let _ = write!(stdout, "{text}");
            return EXIT_OK;
        }
        Ok(ParsedAction::Version) => {
            let _ = writeln!(stdout, "md-ol-pad {VERSION}");
            return EXIT_OK;
        }
        Ok(ParsedAction::Run(cfg)) => cfg,
        Err(msg) => {
            let _ = writeln!(stderr, "error: {msg}");
            let _ = writeln!(stderr, "Run `md-ol-pad --help` for usage.");
            return EXIT_ERROR;
        }
    };

    let file_opts = FileRunOptions {
        mode: config.mode,
        excludes: config.excludes,
    };

    let summary = match process_files(cwd, &config.paths, &file_opts) {
        Ok(summary) => summary,
        Err(err) => {
            let _ = writeln!(stderr, "error: {err}");
            return EXIT_ERROR;
        }
    };

    match config.mode {
        RunMode::Check => {
            if summary.has_changes() {
                for file in &summary.changed_files {
                    let _ = writeln!(
                        stderr,
                        "{}: ordered list leading zeros are not aligned",
                        normalize_display_path(cwd, file)
                    );
                }
                return EXIT_UNFORMATTED;
            }
            let _ = writeln!(
                stdout,
                "md-ol-pad: {} file(s) verified, 0 issues",
                summary.checked_count
            );
            EXIT_OK
        }
        RunMode::Format => {
            if summary.has_changes() {
                let names: Vec<String> = summary
                    .changed_files
                    .iter()
                    .map(|p| normalize_display_path(cwd, p))
                    .collect();
                let _ = writeln!(
                    stdout,
                    "md-ol-pad: formatted {} file(s) ({})",
                    names.len(),
                    names.join(", ")
                );
            } else {
                let _ = writeln!(
                    stdout,
                    "md-ol-pad: {} file(s) already aligned",
                    summary.checked_count
                );
            }
            EXIT_OK
        }
    }
}
