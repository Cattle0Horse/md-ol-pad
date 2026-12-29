//! Command-line argument parsing, help text, and build-time version metadata.

use std::{ffi::OsString, path::PathBuf};

use lexopt::prelude::*;

use crate::files::RunMode;

pub(super) const VERSION: &str = match option_env!("MD_OL_PAD_VERSION") {
    Some(version) if !version.is_empty() => version,
    _ => env!("CARGO_PKG_VERSION"),
};

const HELP_TEXT: &str = "\
md-ol-pad - Align Markdown and MDX ordered list markers with dynamic leading zeros

USAGE:
    md-ol-pad <COMMAND> [OPTIONS] [PATHS...]

COMMANDS:
    check     Check formatting without modifying files (exit 1 on diff)
    format    Format files in place

OPTIONS:
    -h, --help       Print help
    -V, --version    Print version

EXIT CODES:
    0  Success (`check` passed or `format` completed)
    1  Unaligned files found (`check`)
    2  Invalid CLI arguments or I/O error

Run `md-ol-pad <COMMAND> --help` for subcommand options.
";

const CHECK_HELP_TEXT: &str = "\
md-ol-pad check - Check Markdown/MDX ordered list leading zeros without modifying files

USAGE:
    md-ol-pad check [OPTIONS] [PATHS...]

OPTIONS:
    --exclude <GLOB>    Exclude matching relative paths (repeatable)
    -h, --help          Print help
";

const FORMAT_HELP_TEXT: &str = "\
md-ol-pad format - Align Markdown/MDX ordered list leading zeros in place

USAGE:
    md-ol-pad format [OPTIONS] [PATHS...]

OPTIONS:
    --exclude <GLOB>    Exclude matching relative paths (repeatable)
    -h, --help          Print help
";

#[derive(Debug, PartialEq, Eq)]
pub(super) enum ParsedAction {
    Help(&'static str),
    Version,
    Run(CliConfig),
}

#[derive(Debug, PartialEq, Eq)]
pub(super) struct CliConfig {
    pub(super) mode: RunMode,
    pub(super) excludes: Vec<String>,
    pub(super) paths: Vec<PathBuf>,
}

pub(super) fn parse_args<I>(args: I) -> Result<ParsedAction, String>
where
    I: IntoIterator<Item = OsString>,
{
    let mut parser = lexopt::Parser::from_iter(args);
    let Some(first) = parser.next().map_err(|err| err.to_string())? else {
        return Ok(ParsedAction::Help(HELP_TEXT));
    };

    let (mode, help_text) = match first {
        Short('h') | Long("help") => return Ok(ParsedAction::Help(HELP_TEXT)),
        Short('V') | Long("version") => return Ok(ParsedAction::Version),
        Value(val) => match val.to_str() {
            Some("check") => (RunMode::Check, CHECK_HELP_TEXT),
            Some("format") => (RunMode::Format, FORMAT_HELP_TEXT),
            _ => {
                return Err(format!(
                    "unknown command `{}` (expected `check` or `format`)",
                    val.to_string_lossy()
                ));
            }
        },
        _ => return Err(first.unexpected().to_string()),
    };

    let mut excludes = Vec::new();
    let mut paths = Vec::new();

    while let Some(arg) = parser.next().map_err(|err| err.to_string())? {
        match arg {
            Short('h') | Long("help") => return Ok(ParsedAction::Help(help_text)),
            Long("exclude") => {
                let value = parser
                    .value()
                    .map_err(|err| err.to_string())?
                    .string()
                    .map_err(|err| err.to_string())?;
                excludes.push(value);
            }
            Value(val) => paths.push(PathBuf::from(val)),
            _ => return Err(arg.unexpected().to_string()),
        }
    }

    Ok(ParsedAction::Run(CliConfig {
        mode,
        excludes,
        paths,
    }))
}
