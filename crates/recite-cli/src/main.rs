//! The `recite` command line: the terminal adapter.
//!
//! Reads the clock, the environment, the filesystem and standard input, runs a thread
//! pool over the files, and opens a socket when asked to verify a citation. None of that
//! is available to the linter itself, which is the point; this is where the hexagon's
//! boundary is crossed, on purpose, and the attribute below says so.
//!
//! The pieces are `args` (the command line, and the configuration it asks for), `clock`
//! (the year, read once), `environment` (every variable the command line honours, read
//! once), `fsio` (files, and the phase timings), `courtlistener` (the
//! HTTP half of a lookup), `cloud` (the HTTP half of reading a document out of Google
//! Drive or Microsoft 365), `catalog_ui` (`--list-rules` and `--explain`), `inputs`
//! (every input, read on the thread pool and handed over in order), `linted` (a report
//! with its linter) and `run` (the run itself: lint every input, verify, write). This
//! file only maps the run's outcome to an exit code.

// The whole crate, on purpose. An inner attribute at the crate root covers every module
// below it, so this is the one place recite-cli opts out of clippy.toml, and the one file
// of it that tools/check-boundary.sh lists. A module of this crate needs no attribute of
// its own — and one it carried would do nothing.
#![expect(
    clippy::disallowed_methods,
    reason = "the terminal adapter: the clock, files, the environment, threads and sockets"
)]

use std::process::ExitCode;

mod args;
mod catalog_ui;
mod clock;
mod cloud;
mod courtlistener;
mod environment;
mod fsio;
mod inputs;
mod linted;
mod run;

fn main() -> ExitCode {
    match run::run() {
        Ok(code) => ExitCode::from(code),
        // Whoever was reading standard output stopped: `recite --list-rules | head`,
        // or a pager closed at the first screen. That is the reader's decision and
        // nothing went wrong here, so nothing is printed, and the status is the one a
        // shell gives a process the closed pipe ended, which a script knows how to
        // treat. The run was cut short, so it is neither 0 nor 1: there is no verdict.
        Err(e) if run::stdout_closed(&e) => ExitCode::from(run::EXIT_PIPE_CLOSED),
        Err(e) => {
            eprintln!("recite: {e}");
            ExitCode::from(run::EXIT_TOOL_ERROR)
        }
    }
}
