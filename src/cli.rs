use std::{
    ffi::OsString,
    io::{self, Read, Write},
    path::{Path, PathBuf},
};

use lexopt::prelude::*;

use crate::{
    FormatOptions,
    files::{FileRunOptions, WriteMode, is_mdx_path, normalize_display_path, process_files},
    format_ordered_lists,
};

pub const EXIT_OK: u8 = 0;
pub const EXIT_UNFORMATTED: u8 = 1;
pub const EXIT_ERROR: u8 = 2;

const VERSION: &str = match option_env!("MD_OL_PAD_VERSION") {
    Some(version) if !version.is_empty() => version,
    _ => env!("CARGO_PKG_VERSION"),
};

const HELP_TEXT: &str = "\
md-ol-pad - Align Markdown and MDX ordered list markers with dynamic leading zeros

USAGE:
    md-ol-pad [OPTIONS] [PATHS...]

OPTIONS:
    --check                   Check formatting without modifying files (exit 1 on diff)
    --fail-on-change          Format files in place and exit 1 if any file changed
    --stdin                   Read Markdown/MDX from stdin and write result to stdout
    --stdin-filename <PATH>   Hint path for --stdin (enables MDX when ending with .mdx)
    --mdx                     Force MDX parsing mode
    --exclude <GLOB>          Exclude matching relative paths (repeatable)
    --no-ignore               Do not use .gitignore or default ignored directories
    -h, --help                Print help
    -V, --version             Print version

EXIT CODES:
    0  Success (all files aligned or formatted in write mode)
    1  Unaligned files found (--check) or files modified (--fail-on-change)
    2  Invalid CLI arguments or I/O error
";

#[derive(Debug, PartialEq, Eq)]
enum ParsedAction {
    Help,
    Version,
    Run(CliConfig),
}

#[derive(Debug, PartialEq, Eq)]
struct CliConfig {
    mode: WriteMode,
    stdin: bool,
    stdin_filename: Option<PathBuf>,
    force_mdx: bool,
    no_ignore: bool,
    excludes: Vec<String>,
    paths: Vec<PathBuf>,
}

fn parse_args<I>(args: I) -> Result<ParsedAction, String>
where
    I: IntoIterator<Item = OsString>,
{
    let mut parser = lexopt::Parser::from_iter(args);
    let mut check = false;
    let mut fail_on_change = false;
    let mut stdin = false;
    let mut stdin_filename: Option<PathBuf> = None;
    let mut force_mdx = false;
    let mut no_ignore = false;
    let mut excludes = Vec::new();
    let mut paths = Vec::new();

    while let Some(arg) = parser.next().map_err(|err| err.to_string())? {
        match arg {
            Short('h') | Long("help") => return Ok(ParsedAction::Help),
            Short('V') | Long("version") => return Ok(ParsedAction::Version),
            Long("check") => check = true,
            Long("fail-on-change") => fail_on_change = true,
            Long("stdin") => stdin = true,
            Long("stdin-filename") => {
                let value = parser.value().map_err(|err| err.to_string())?;
                stdin_filename = Some(PathBuf::from(value));
            }
            Long("mdx") => force_mdx = true,
            Long("exclude") => {
                let value = parser
                    .value()
                    .map_err(|err| err.to_string())?
                    .string()
                    .map_err(|err| err.to_string())?;
                excludes.push(value);
            }
            Long("no-ignore") => no_ignore = true,
            Value(val) => paths.push(PathBuf::from(val)),
            _ => return Err(arg.unexpected().to_string()),
        }
    }

    if check && fail_on_change {
        return Err("cannot combine `--check` and `--fail-on-change`".to_string());
    }
    if stdin && !paths.is_empty() {
        return Err("cannot pass file paths when `--stdin` is set".to_string());
    }
    if !stdin && stdin_filename.is_some() {
        return Err("`--stdin-filename` requires `--stdin`".to_string());
    }

    let mode = if check {
        WriteMode::Check
    } else if fail_on_change {
        WriteMode::FailOnChange
    } else {
        WriteMode::Write
    };

    Ok(ParsedAction::Run(CliConfig {
        mode,
        stdin,
        stdin_filename,
        force_mdx,
        no_ignore,
        excludes,
        paths,
    }))
}

/// Runs the CLI against injected I/O streams and working directory (directly testable in-process).
pub fn run<I, R, W1, W2>(
    args: I,
    cwd: &Path,
    mut stdin_reader: R,
    mut stdout: W1,
    mut stderr: W2,
) -> u8
where
    I: IntoIterator<Item = OsString>,
    R: Read,
    W1: Write,
    W2: Write,
{
    let config = match parse_args(args) {
        Ok(ParsedAction::Help) => {
            let _ = write!(stdout, "{HELP_TEXT}");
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

    if config.stdin {
        return run_stdin(&config, &mut stdin_reader, &mut stdout, &mut stderr);
    }

    let file_opts = FileRunOptions {
        mode: config.mode,
        force_mdx: config.force_mdx,
        no_ignore: config.no_ignore,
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
        WriteMode::Check => {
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
        WriteMode::FailOnChange => {
            if summary.has_changes() {
                for file in &summary.changed_files {
                    let _ = writeln!(
                        stderr,
                        "{}: aligned ordered list leading zeros",
                        normalize_display_path(cwd, file)
                    );
                }
                return EXIT_UNFORMATTED;
            }
            EXIT_OK
        }
        WriteMode::Write => {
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

fn run_stdin<R: Read, W1: Write, W2: Write>(
    config: &CliConfig,
    stdin_reader: &mut R,
    stdout: &mut W1,
    stderr: &mut W2,
) -> u8 {
    let mut input = String::new();
    if let Err(err) = stdin_reader.read_to_string(&mut input) {
        let _ = writeln!(stderr, "error: failed to read stdin: {err}");
        return EXIT_ERROR;
    }

    let mdx = config.force_mdx || config.stdin_filename.as_deref().is_some_and(is_mdx_path);

    let result = format_ordered_lists(&input, FormatOptions { mdx });

    match config.mode {
        WriteMode::Check => {
            if result.changed {
                EXIT_UNFORMATTED
            } else {
                EXIT_OK
            }
        }
        WriteMode::FailOnChange => {
            if let Err(err) = stdout.write_all(result.content.as_bytes()) {
                let _ = writeln!(stderr, "error: failed to write stdout: {err}");
                return EXIT_ERROR;
            }
            if result.changed {
                EXIT_UNFORMATTED
            } else {
                EXIT_OK
            }
        }
        WriteMode::Write => {
            if let Err(err) = stdout.write_all(result.content.as_bytes()) {
                let _ = writeln!(stderr, "error: failed to write stdout: {err}");
                return EXIT_ERROR;
            }
            EXIT_OK
        }
    }
}

/// Entrypoint invoked by `main.rs`.
pub fn run_main() -> u8 {
    let cwd = match std::env::current_dir() {
        Ok(dir) => dir,
        Err(err) => {
            eprintln!("error: failed to determine current directory: {err}");
            return EXIT_ERROR;
        }
    };
    run(
        std::env::args_os(),
        &cwd,
        io::stdin().lock(),
        io::stdout().lock(),
        io::stderr().lock(),
    )
}
