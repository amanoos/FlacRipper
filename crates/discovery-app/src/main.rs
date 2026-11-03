mod probe;
mod read_test;
mod report_cmd;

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
    /// Probe a drive and write a JSON and a Markdown report.
    Report {
        /// Drive letter of the optical drive, for example G:
        #[arg(long, value_parser = probe::parse_drive)]
        drive: char,
        /// Directory for the report files
        #[arg(long, default_value = "reports")]
        out: PathBuf,
        /// Free-text description of the disc in the drive, recorded in the report
        #[arg(long)]
        media: Option<String>,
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
        Cmd::Report { drive, out, media } => match report_cmd::run(drive, &out, media) {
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
            Err(failure) => {
                eprintln!("error: {failure}");
                ExitCode::from(read_test::exit_code(&failure))
            }
        },
    }
}
