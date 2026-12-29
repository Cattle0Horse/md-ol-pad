//! CLI entrypoint, argument parsing, and exit-code contract.

mod args;
mod runner;

use std::io;

pub use runner::{EXIT_ERROR, EXIT_OK, EXIT_UNFORMATTED, run};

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
        io::stdout().lock(),
        io::stderr().lock(),
    )
}
