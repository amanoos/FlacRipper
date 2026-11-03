mod probe;
mod read_test;

use std::path::PathBuf;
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
    /// Read one audio track to a raw PCM file and print its checksums.
    ReadTest {
        /// Drive letter of the optical drive, for example G:
        #[arg(long, value_parser = probe::parse_drive)]
        drive: char,
        /// Track number to read (must be an audio track)
        #[arg(long, value_parser = clap::value_parser!(u8).range(1..=99))]
        track: u8,
        /// Directory for the .pcm output
        #[arg(long, default_value = "reports")]
        out: PathBuf,
        /// Replace an existing output file instead of refusing
        #[arg(long)]
        overwrite: bool,
    },
}

/// Exit code for a usage problem (see SPEC-discovery-app.md); clap uses the same code.
const EXIT_USAGE: u8 = 2;
/// Exit code for "no drive / no access / device error".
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
        Cmd::ReadTest {
            drive,
            track,
            out,
            overwrite,
        } => match read_test::run(drive, track, &out, overwrite) {
            Ok(()) => ExitCode::SUCCESS,
            Err(read_test::Failure::Usage(m)) => {
                eprintln!("error: {m}");
                ExitCode::from(EXIT_USAGE)
            }
            Err(read_test::Failure::Device(m)) => {
                eprintln!("error: {m}");
                ExitCode::from(EXIT_DEVICE)
            }
        },
    }
}
