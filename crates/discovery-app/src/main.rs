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
        /// Also run the repeat-read test on this audio track (reads the disc several times)
        #[arg(long, value_parser = clap::value_parser!(u8).range(1..=99))]
        repeat_track: Option<u8>,
        /// Number of passes for the repeat-read test
        #[arg(long, default_value_t = 3, value_parser = clap::value_parser!(u32).range(2..=20))]
        repeat_passes: u32,
        /// How many sectors from the start of the track the repeat-read test covers
        #[arg(long, default_value_t = 5000, value_parser = clap::value_parser!(u32).range(1..))]
        repeat_sectors: u32,
        /// A drive-offset list (JSON) to use instead of the single-entry list built into the tool
        #[arg(long)]
        offsets_file: Option<PathBuf>,
        /// Also run the audio cache test with this many trials (3 to 20; each takes a few seconds)
        #[arg(long, value_parser = clap::value_parser!(u32).range(3..=20))]
        cache_trials: Option<u32>,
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
        /// Read the track this many times and compare the passes (2 to 20)
        #[arg(long, value_parser = clap::value_parser!(u32).range(2..=20))]
        repeat: Option<u32>,
        /// Only read the first N sectors of the track
        #[arg(long, value_parser = clap::value_parser!(u32).range(1..))]
        sectors: Option<u32>,
        /// Free-text description of the disc, recorded with a repeat-read result
        #[arg(long)]
        media: Option<String>,
    },
}

/// Exit code for a usage problem, matching what clap uses for bad arguments.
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
        Cmd::Report {
            drive,
            out,
            media,
            repeat_track,
            repeat_passes,
            repeat_sectors,
            offsets_file,
            cache_trials,
        } => {
            let offsets = match report_cmd::load_offsets(offsets_file.as_deref()) {
                Ok(offsets) => offsets,
                Err(e) => {
                    eprintln!("error: {e}");
                    return ExitCode::from(EXIT_USAGE);
                }
            };
            let repeat = repeat_track.map(|track| report_cmd::RepeatPlan {
                track,
                passes: repeat_passes,
                sectors: repeat_sectors,
            });
            match report_cmd::run(drive, &out, &offsets, media, repeat, cache_trials) {
                Ok(()) => ExitCode::SUCCESS,
                Err(e) => {
                    eprintln!("error: {e}");
                    ExitCode::from(EXIT_DEVICE)
                }
            }
        }
        Cmd::ReadTest {
            drive,
            track,
            out,
            overwrite,
            repeat,
            sectors,
            media,
        } => match read_test::run(
            drive,
            track,
            &out,
            overwrite,
            repeat,
            sectors,
            media.as_deref(),
        ) {
            Ok(()) => ExitCode::SUCCESS,
            Err(failure) => {
                eprintln!("error: {failure}");
                ExitCode::from(read_test::exit_code(&failure))
            }
        },
    }
}
