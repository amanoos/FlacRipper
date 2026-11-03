mod probe;

use std::process::ExitCode;

use clap::{Parser, Subcommand};

/// Read-only optical drive capability discovery utility.
#[derive(Parser)]
#[command(
    name = "discovery",
    version,
    about = "Read-only optical drive capability discovery utility"
)]
struct Cli {
    #[command(subcommand)]
    command: Cmd,
}

#[derive(Subcommand)]
enum Cmd {
    /// Identify a drive and show what it reports about itself.
    Probe {
        /// Drive letter of the optical drive, for example G: (default: probe every optical drive)
        #[arg(long, value_parser = probe::parse_drive)]
        drive: Option<char>,
    },
}

/// Exit code for "no drive / no access / device error" (see SPEC-discovery-app.md).
const EXIT_DEVICE: u8 = 3;

fn main() -> ExitCode {
    match Cli::parse().command {
        Cmd::Probe { drive } => match probe::run(drive) {
            Ok(()) => ExitCode::SUCCESS,
            Err(e) => {
                eprintln!("error: {e}");
                ExitCode::from(EXIT_DEVICE)
            }
        },
    }
}
