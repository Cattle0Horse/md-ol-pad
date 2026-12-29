use std::process::ExitCode;

fn main() -> ExitCode {
    ExitCode::from(md_ol_pad::cli::run_main())
}
