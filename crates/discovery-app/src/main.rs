use app_core::{
    accuraterip_cmd, auto_cmd, cover_cmd, ctdb_cmd, cue_cmd, encode_cmd, enhance_cmd, eta_cmd,
    metadata_cmd, musicbrainz_cmd, probe, read_test, report_cmd, rip_cmd, subchannel_cmd,
};

use std::path::PathBuf;
use std::process::ExitCode;

use clap::{Parser, Subcommand};
use flac_output::BitDepth;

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
        /// Fetch the published AccurateRip drive-offset list now (one HTTPS request to
        /// accuraterip.com) and use it instead of the built-in single-entry list. The page is
        /// copyrighted and states no licence, so the fetched list is only saved next to the
        /// reports for your own use. Without this flag the tool makes no network request
        #[arg(long, conflicts_with = "offsets_file")]
        online_lookups: bool,
        /// Also run the audio cache test with this many trials (3 to 20; each takes a few seconds)
        #[arg(long, value_parser = clap::value_parser!(u32).range(3..=20))]
        cache_trials: Option<u32>,
        /// Also run the overlap test: reads that overlap, split commands differently, or follow
        /// a seek must agree sample for sample (1 to 10 repeats; each takes a few seconds)
        #[arg(long, value_parser = clap::value_parser!(u32).range(1..=10))]
        overlap_repeats: Option<u32>,
        /// Do not read before LBA 0 (the pregap) or past the lead-out
        #[arg(long)]
        skip_edge_probes: bool,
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
    /// Print the AccurateRip disc IDs and database file name of the disc in the drive. Reads the
    /// table of contents only; makes no network request.
    #[command(name = "accuraterip-ids")]
    AccurateripIds {
        /// Drive letter of the optical drive, for example G:
        #[arg(long, value_parser = probe::parse_drive)]
        drive: char,
    },
    /// Compute the AccurateRip v1 and v2 checksums of one whole track, from a raw PCM file as
    /// rip writes it or from a FLAC file (16-bit stereo 44.1 kHz).
    Checksum {
        /// The PCM file of one whole track
        #[arg(long, conflicts_with = "flac", required_unless_present = "flac")]
        pcm: Option<PathBuf>,
        /// The FLAC file of one whole track, for example one made by another ripper
        #[arg(long)]
        flac: Option<PathBuf>,
        /// The track number on the disc
        #[arg(long, value_parser = clap::value_parser!(u8).range(1..=99))]
        track: u8,
        /// How many audio tracks the disc has
        #[arg(long, value_parser = clap::value_parser!(u8).range(1..=99))]
        of: u8,
    },
    /// Compare a finished rip log with a saved AccurateRip database file for the disc. Reads
    /// files only; makes no network request.
    Check {
        /// The trackNN.rip.json written by rip
        #[arg(long)]
        log: PathBuf,
        /// The saved database file (dBAR-...bin) for this disc
        #[arg(long)]
        entry: PathBuf,
    },
    /// Write a CUE sheet for FLAC files that were already ripped with metadata (it names them and
    /// lists the audio tracks). Reads the table of contents only; makes no network request.
    #[command(name = "cue")]
    Cue {
        /// Drive letter of the optical drive, for example G:
        #[arg(long, value_parser = probe::parse_drive)]
        drive: char,
        /// The album metadata file the FLAC files were made with
        #[arg(long)]
        metadata: PathBuf,
        /// The output folder the rip wrote to
        #[arg(long, default_value = "rips")]
        out: PathBuf,
        /// `flat` if the files are trackNN.flac (default: the album layout)
        #[arg(long, value_parser = ["album", "flat"])]
        layout: Option<String>,
        /// Replace an existing sheet instead of refusing
        #[arg(long)]
        overwrite: bool,
        /// A sub-channel scan for this disc: the sheet gets ISRC and CATALOG lines and the
        /// pre-gaps as REM PREGAP comments (what the disc advertises, not compared with any
        /// database)
        #[arg(long)]
        subchannel: Option<PathBuf>,
        /// With --subchannel: write the pre-gaps as INDEX 00 in the layout EAC and CUETools use.
        /// foobar2000 rejects such a sheet ("invalid index list").
        #[arg(long, requires = "subchannel")]
        eac_index00: bool,
    },
    /// Write a metadata file to fill in (album, artist, titles) for the disc in the drive. Reads
    /// the table of contents, and the CD-Text with --cd-text; makes no network request.
    #[command(name = "metadata-template")]
    MetadataTemplate {
        /// Drive letter of the optical drive, for example G:
        #[arg(long, value_parser = probe::parse_drive)]
        drive: char,
        /// The metadata file to write
        #[arg(long, default_value = "album.json")]
        out: PathBuf,
        /// Fill in what the disc's CD-Text carries (reading it can take several seconds)
        #[arg(long)]
        cd_text: bool,
        /// Replace an existing file instead of refusing
        #[arg(long)]
        overwrite: bool,
    },
    /// Check a metadata file and show the tags and file paths it would give. Reads files only;
    /// makes no network request and needs no drive.
    #[command(name = "metadata-check")]
    MetadataCheck {
        /// The metadata file
        #[arg(long)]
        metadata: PathBuf,
        /// The disc has audio tracks 1 to this number (default: the tracks the file lists)
        #[arg(long, value_parser = clap::value_parser!(u8).range(1..=99))]
        tracks: Option<u8>,
        /// The output folder the paths are checked against
        #[arg(long, default_value = "rips")]
        out: PathBuf,
    },
    /// Print the CTDB (CUETools database) disc ID and lookup URL of the disc in the drive. Reads
    /// the table of contents only; makes no network request.
    #[command(name = "ctdb-id")]
    CtdbId {
        /// Drive letter of the optical drive, for example G:
        #[arg(long, value_parser = probe::parse_drive)]
        drive: char,
    },
    /// Compute the CTDB whole-disc CRC32 of FLAC track files (16-bit stereo 44.1 kHz) given in
    /// disc order, for example another ripper's files, to compare with its log. Reads files only.
    #[command(name = "ctdb-crc")]
    CtdbCrc {
        /// Every audio track of the disc as a FLAC file, in disc order
        #[arg(long, num_args = 1.., required = true)]
        flac: Vec<PathBuf>,
    },
    /// Compare a finished rip log with a saved CTDB response (XML) for the disc. Reads files
    /// only; makes no network request.
    #[command(name = "ctdb-check")]
    CtdbCheck {
        /// The trackNN.rip.json written by rip
        #[arg(long)]
        log: PathBuf,
        /// The saved CTDB response for this disc
        #[arg(long)]
        response: PathBuf,
    },
    /// Check a cover picture (JPEG or PNG) the way `rip --cover` will and describe it. Reads the
    /// file only; makes no network request.
    #[command(name = "cover-check")]
    CoverCheck {
        /// The picture file
        #[arg(long)]
        cover: PathBuf,
    },
    /// Fetch the front cover of the release named in a metadata file from the Cover Art Archive
    /// (one announced lookup; its redirects to archive.org are followed; uses --contact or
    /// FLACRIPPER_CONTACT if given, else the project web page) and save it as a picture file for `rip --cover`.
    #[command(name = "cover-fetch")]
    CoverFetch {
        /// The metadata file, which must name musicbrainz_release_id
        #[arg(long)]
        metadata: PathBuf,
        /// Who the Archive may contact about this program: your name and a web address or
        /// e-mail. Sent in the requests only; never written to a file. Default: FLACRIPPER_CONTACT, else the project web page.
        #[arg(long)]
        contact: Option<String>,
        /// Which size to ask for
        #[arg(long, value_parser = ["250", "500", "1200", "original"], default_value = "500")]
        size: String,
        /// The picture file to write
        #[arg(long)]
        out: PathBuf,
        /// Replace an existing file instead of refusing
        #[arg(long)]
        overwrite: bool,
    },
    /// Ask the drive for the Q sub-channel of a few sectors of the first audio track, each way
    /// the tool can, and say whether the frames pass their CRC. Read-only (READ CD, the command
    /// that reads audio); makes no network request.
    #[command(name = "subchannel-probe")]
    SubchannelProbe {
        /// Drive letter of the optical drive, for example G:
        #[arg(long, value_parser = probe::parse_drive)]
        drive: char,
    },
    /// One command for a whole disc: look the disc up (with --online), fetch the cover, scan the
    /// sub-channel, rip every audio track securely to FLAC with tags, cover and a CUE sheet, and
    /// write a disc summary. It stops at the first thing that needs you (several MusicBrainz
    /// candidates, output that already exists). Without --online nothing touches the network.
    #[command(name = "auto")]
    Auto {
        /// Drive letter of the optical drive, for example G:
        #[arg(long, value_parser = probe::parse_drive)]
        drive: char,
        /// Directory for everything the run writes
        #[arg(long, default_value = "rips")]
        out: PathBuf,
        /// Replace existing output instead of stopping
        #[arg(long)]
        overwrite: bool,
        /// Allow the MusicBrainz, CTDB (when MusicBrainz cannot name the disc) and Cover Art Archive requests (each announced; the contact is --contact or FLACRIPPER_CONTACT if given, else the project web page)
        #[arg(long)]
        online: bool,
        /// Who the services may contact about this program: your name and a web address or
        /// e-mail. Sent in the requests only; never written to a file. Default: FLACRIPPER_CONTACT, else the project web page
        #[arg(long)]
        contact: Option<String>,
        /// Use this album metadata file instead of a MusicBrainz lookup
        #[arg(long, conflicts_with = "cd_text")]
        metadata: Option<PathBuf>,
        /// Use the disc's own CD-Text instead of a lookup
        #[arg(long)]
        cd_text: bool,
        /// Which candidate to use: N for MusicBrainz's list, ctdb:N for CTDB's
        #[arg(long)]
        pick: Option<app_core::sources::Pick>,
        /// Name the disc from one MusicBrainz release: its musicbrainz.org/release/... address, or its ID. One request is sent for that release alone (needs --online)
        #[arg(long, conflicts_with_all = ["metadata", "cd_text"])]
        release: Option<String>,
        /// Do not fetch or embed a cover
        #[arg(long)]
        no_cover: bool,
        /// Do not scan the sub-channel
        #[arg(long)]
        no_subchannel: bool,
        /// Do not write a CUE sheet
        #[arg(long)]
        no_cue: bool,
        /// Print the plan and read only the table of contents
        #[arg(long)]
        dry_run: bool,
        /// Sample offset (default: the drive's validated offset, if it has one)
        #[arg(long, allow_hyphen_values = true)]
        offset: Option<i32>,
        /// Reads of one sector before giving up, counting the two regular passes
        #[arg(long, default_value_t = 8, value_parser = clap::value_parser!(u32).range(3..=64))]
        max_reads: u32,
        /// FLAC compression level 0 to 8
        #[arg(long, default_value_t = 8, value_parser = clap::value_parser!(u8).range(0..=8))]
        flac_level: u8,
        /// Compare each track with this saved AccurateRip database file (offline)
        #[arg(long)]
        accuraterip_entry: Option<PathBuf>,
        /// Compare each track with this saved CTDB response (offline)
        #[arg(long)]
        ctdb_response: Option<PathBuf>,
    },
    /// Read the disc's Q sub-channel (read-only, READ CD): where each track's pre-gap starts, each
    /// track's ISRC and the catalogue number, all as the disc advertises them (CRC-checked, not
    /// compared with any database). Prints a table and, with --out, saves a scan file for
    /// `rip --subchannel` and `cue --subchannel`.
    #[command(name = "subchannel")]
    Subchannel {
        /// Drive letter of the optical drive, for example G:
        #[arg(long, value_parser = probe::parse_drive)]
        drive: char,
        /// Save the scan to this file (JSON)
        #[arg(long)]
        out: Option<PathBuf>,
        /// Replace an existing scan file instead of refusing
        #[arg(long)]
        overwrite: bool,
    },
    /// Estimate how long ripping the disc in the drive would take: reading it twice, encoding and
    /// checking the FLAC files, and (unless --no-scan) the sub-channel scan. Reads only the table
    /// of contents; starts nothing and writes nothing. It is an estimate for a clean disc, not a
    /// promise: a scratched disc takes longer. It uses the drive's earlier rips when there are some.
    #[command(name = "eta")]
    Eta {
        /// Drive letter of the optical drive, for example G:
        #[arg(long, value_parser = probe::parse_drive)]
        drive: char,
        /// Leave the sub-channel scan out of the estimate
        #[arg(long)]
        no_scan: bool,
    },
    /// Validate a saved sub-channel scan file and show it. Reads the file only; needs no drive.
    #[command(name = "subchannel-check")]
    SubchannelCheck {
        /// The scan file written by `subchannel --out`
        #[arg(long)]
        scan: PathBuf,
    },
    /// Print the MusicBrainz disc ID, lookup URL and disc page of the disc in the drive. Reads
    /// the table of contents only; makes no network request.
    #[command(name = "musicbrainz-id")]
    MusicbrainzId {
        /// Drive letter of the optical drive, for example G:
        #[arg(long, value_parser = probe::parse_drive)]
        drive: char,
    },
    /// List the MusicBrainz releases for the disc and write the chosen one as a metadata file to
    /// review. With --drive it asks MusicBrainz (one request, announced first, uses --contact or
    /// FLACRIPPER_CONTACT if given, else the project web page); with --response it reads a saved answer and uses no network.
    #[command(name = "musicbrainz-lookup")]
    MusicbrainzLookup {
        /// Drive letter of the optical drive, for example G:
        #[arg(long, value_parser = probe::parse_drive, required_unless_present = "response")]
        drive: Option<char>,
        /// A saved answer (musicbrainz-<discid>.json) to read instead of asking MusicBrainz
        #[arg(long, conflicts_with_all = ["contact", "fuzzy"])]
        response: Option<PathBuf>,
        /// Who MusicBrainz may contact about this program: your name and a web address or e-mail.
        /// Sent in the request only; never written to a file. Default: FLACRIPPER_CONTACT, else the project web page
        #[arg(long)]
        contact: Option<String>,
        /// Also send the track offsets, so near matches are listed too (marked approximate)
        #[arg(long)]
        fuzzy: bool,
        /// Which candidate to write when several match
        #[arg(long, value_parser = clap::value_parser!(u16).range(1..))]
        pick: Option<u16>,
        /// The metadata file to write; the saved answer goes beside it
        #[arg(long)]
        out: PathBuf,
        /// Replace existing files instead of refusing
        #[arg(long)]
        overwrite: bool,
    },
    /// Make a FLAC file from a raw PCM file (16-bit stereo, 44.1 kHz, as `rip` writes) and check
    /// it by decoding it again. Needs no drive.
    Encode {
        /// The PCM file to encode
        #[arg(long)]
        pcm: PathBuf,
        /// The FLAC file to write (default: the PCM file's name with .flac)
        #[arg(long)]
        out: Option<PathBuf>,
        /// Compression level, 0 (fastest) to 8 (smallest)
        #[arg(long, default_value_t = 5, value_parser = clap::value_parser!(u8).range(0..=8))]
        flac_level: u8,
        /// Replace an existing FLAC file instead of refusing
        #[arg(long)]
        overwrite: bool,
    },
    /// Make a processed copy of a ripped disc with a sound profile (gain and EQ), in a folder of
    /// its own: `Enhanced` under the output folder. The ripped files are only read, never
    /// changed. Needs no drive; makes no network request.
    Enhance {
        /// The disc's folder of ripped FLAC files
        #[arg(long, required_unless_present = "list_profiles")]
        album: Option<PathBuf>,
        /// The id of the sound profile to use (see --list-profiles)
        #[arg(long, required_unless_present = "list_profiles")]
        profile: Option<String>,
        /// Bits per sample of the new files. 24 keeps the precision of the processing; it adds no
        /// detail that was not on the CD
        #[arg(long, value_parser = ["16", "24"], default_value = "24")]
        bits: String,
        /// The output folder that gets the `Enhanced` folder (default: the window's output folder)
        #[arg(long)]
        out: Option<PathBuf>,
        /// Replace an earlier export of the same disc and profile instead of refusing
        #[arg(long)]
        overwrite: bool,
        /// List the sound profiles, built in and your own, and stop
        #[arg(long, conflicts_with_all = ["album", "profile", "out", "overwrite"])]
        list_profiles: bool,
    },
    /// Read one audio track securely (every sector read at least twice, cache flushed between
    /// the reads) and write raw PCM plus a rip log.
    Rip {
        /// Drive letter of the optical drive, for example G:
        #[arg(long, value_parser = probe::parse_drive)]
        drive: char,
        /// Track number to rip (must be an audio track)
        #[arg(long, value_parser = clap::value_parser!(u8).range(1..=99), required_unless_present = "all")]
        track: Option<u8>,
        /// Rip every audio track on the disc, one after another (data tracks are skipped). All
        /// outputs and offsets are checked before the first sector is read
        #[arg(long, conflicts_with = "track")]
        all: bool,
        /// Directory for the .pcm file and the rip log
        #[arg(long, default_value = "rips")]
        out: PathBuf,
        /// Replace existing output files instead of refusing
        #[arg(long)]
        overwrite: bool,
        /// Sample offset to apply (default: none). Recorded in the log as unvalidated, unless it
        /// equals an offset a recorded measurement has validated for this exact drive model and
        /// firmware revision, in which case the log carries that record
        #[arg(long, allow_hyphen_values = true)]
        offset: Option<i32>,
        /// Reads of one sector before giving up, counting the two regular passes
        #[arg(long, default_value_t = 8, value_parser = clap::value_parser!(u32).range(3..=64))]
        max_reads: u32,
        /// Free-text description of the disc, recorded in the log
        #[arg(long)]
        media: Option<String>,
        /// Compare each track with this saved AccurateRip database file for the disc (offline;
        /// the file is never fetched by this tool)
        #[arg(long)]
        accuraterip_entry: Option<PathBuf>,
        /// Compare each track with this saved CTDB response for the disc (offline; the response
        /// is never fetched by this tool)
        #[arg(long, conflicts_with = "ctdb")]
        ctdb_response: Option<PathBuf>,
        /// Tag and name the FLAC files from this album metadata file (see metadata-template and
        /// metadata-check)
        #[arg(long, conflicts_with = "cd_text")]
        metadata: Option<PathBuf>,
        /// Tag and name the FLAC files from the disc's own CD-Text instead of a file
        #[arg(long)]
        cd_text: bool,
        /// With metadata: `flat` keeps the plain trackNN.flac names (default: `album`, the folder
        /// layout artist/year - album/NN - title.flac)
        #[arg(long, value_parser = ["album", "flat"])]
        layout: Option<String>,
        /// With --all: write a CUE sheet beside the FLAC files after the last track (needs --flac
        /// and --metadata or --cd-text). It lists only what the tool knows: no INDEX 00, ISRC or
        /// CATALOG
        // `requires` alone lets `--track --cue` through: clap drops a requirement that conflicts
        // with an argument that was given.
        #[arg(long, requires = "all", conflicts_with = "track")]
        cue: bool,
        /// Store this JPEG or PNG as the front cover of every FLAC file (needs --flac). It is
        /// checked before any sector is read; it is decoration, not evidence about the rip
        #[arg(long, requires = "flac")]
        cover: Option<PathBuf>,
        /// A sub-channel scan for this disc (from `subchannel --out`, needs --flac): its ISRCs
        /// become FLAC tags and, with --cue, ISRC, CATALOG and pre-gap comments go into the sheet. What the
        /// disc advertises, not compared with any database
        #[arg(long, requires = "flac")]
        subchannel: Option<PathBuf>,
        /// Ask the CTDB server about this disc (one HTTPS request to db.cue.tools, sending only
        /// the table of contents), keep the answer next to the rip and compare each track with
        /// it. A failed request never stops the rip
        #[arg(long)]
        ctdb: bool,
        /// Also make a FLAC file from each finished track, decode it again and compare it with
        /// the PCM that was read (the PCM is kept unless --delete-pcm is given)
        #[arg(long)]
        flac: bool,
        /// FLAC compression level, 0 (fastest) to 8 (smallest)
        #[arg(long, default_value_t = 5, value_parser = clap::value_parser!(u8).range(0..=8), requires = "flac")]
        flac_level: u8,
        /// Delete each PCM file once its FLAC file has been decoded again and matched
        #[arg(long, requires = "flac")]
        delete_pcm: bool,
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
            online_lookups,
            cache_trials,
            overlap_repeats,
            skip_edge_probes,
        } => {
            let offsets = if online_lookups {
                eprintln!("Fetching the drive-offset list from accuraterip.com (one request)...");
                match report_cmd::online_offsets(&out) {
                    Ok((snapshot, saved)) => {
                        eprintln!(
                            "Fetched {} drives ({} purged, {} with conflicting rows); copy saved to {}",
                            snapshot.entries.len(),
                            snapshot.purged.len(),
                            snapshot.ambiguous.len(),
                            saved.display()
                        );
                        snapshot
                    }
                    Err(e) => {
                        eprintln!(
                            "warning: online offset lookup failed: {e}\nUsing the built-in \
                             single-entry list instead."
                        );
                        drive_characterization::OffsetSnapshot::bundled()
                    }
                }
            } else {
                match report_cmd::load_offsets(offsets_file.as_deref()) {
                    Ok(offsets) => offsets,
                    Err(e) => {
                        eprintln!("error: {e}");
                        return ExitCode::from(EXIT_USAGE);
                    }
                }
            };
            let repeat = repeat_track.map(|track| report_cmd::RepeatPlan {
                track,
                passes: repeat_passes,
                sectors: repeat_sectors,
            });
            let tests = report_cmd::ExtraTests {
                repeat,
                cache_trials,
                overlap_repeats,
                skip_edge_probes,
            };
            match report_cmd::run(drive, &out, &offsets, media, &tests) {
                Ok(code) => ExitCode::from(code),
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
        Cmd::AccurateripIds { drive } => match accuraterip_cmd::run_ids(drive) {
            Ok(()) => ExitCode::SUCCESS,
            Err(failure) => {
                eprintln!("error: {failure}");
                ExitCode::from(read_test::exit_code(&failure))
            }
        },
        Cmd::Checksum {
            pcm,
            flac,
            track,
            of,
        } => {
            let args = accuraterip_cmd::ChecksumArgs {
                audio: match (pcm, flac) {
                    (Some(path), _) => accuraterip_cmd::Audio::Pcm(path),
                    (None, Some(path)) => accuraterip_cmd::Audio::Flac(path),
                    (None, None) => unreachable!("clap requires one of --pcm and --flac"),
                },
                track,
                of,
            };
            match accuraterip_cmd::run_checksum(&args) {
                Ok(_) => ExitCode::SUCCESS,
                Err(failure) => {
                    eprintln!("error: {failure}");
                    ExitCode::from(read_test::exit_code(&failure))
                }
            }
        }
        Cmd::Check { log, entry } => {
            match accuraterip_cmd::run_check(&accuraterip_cmd::CheckArgs { log, entry }) {
                Ok(_) => ExitCode::SUCCESS,
                Err(failure) => {
                    eprintln!("error: {failure}");
                    ExitCode::from(read_test::exit_code(&failure))
                }
            }
        }
        Cmd::MetadataTemplate {
            drive,
            out,
            cd_text,
            overwrite,
        } => match metadata_cmd::run_template(&metadata_cmd::TemplateArgs {
            drive,
            out,
            cd_text,
            overwrite,
        }) {
            Ok(text) => {
                print!("{text}");
                ExitCode::SUCCESS
            }
            Err(failure) => {
                eprintln!("error: {failure}");
                ExitCode::from(read_test::exit_code(&failure))
            }
        },
        Cmd::MetadataCheck {
            metadata,
            tracks,
            out,
        } => match metadata_cmd::run_check(&metadata_cmd::CheckArgs {
            metadata,
            tracks,
            out_dir: out,
        }) {
            Ok(text) => {
                print!("{text}");
                ExitCode::SUCCESS
            }
            Err(failure) => {
                eprintln!("error: {failure}");
                ExitCode::from(read_test::exit_code(&failure))
            }
        },
        Cmd::CtdbId { drive } => match ctdb_cmd::run_ids(drive) {
            Ok(()) => ExitCode::SUCCESS,
            Err(failure) => {
                eprintln!("error: {failure}");
                ExitCode::from(read_test::exit_code(&failure))
            }
        },
        Cmd::Cue {
            drive,
            metadata,
            out,
            layout,
            overwrite,
            subchannel,
            eac_index00,
        } => match cue_cmd::run_cue(&cue_cmd::CueArgs {
            drive,
            metadata,
            out_dir: out,
            flat: layout.as_deref() == Some("flat"),
            overwrite,
            subchannel,
            eac_index00,
        }) {
            Ok(text) => {
                print!("{text}");
                ExitCode::SUCCESS
            }
            Err(failure) => {
                eprintln!("error: {failure}");
                ExitCode::from(read_test::exit_code(&failure))
            }
        },
        Cmd::Auto {
            drive,
            out,
            overwrite,
            online,
            contact,
            metadata,
            cd_text,
            pick,
            release,
            no_cover,
            no_subchannel,
            no_cue,
            dry_run,
            offset,
            max_reads,
            flac_level,
            accuraterip_entry,
            ctdb_response,
        } => {
            let contact = contact.or_else(|| std::env::var("FLACRIPPER_CONTACT").ok());
            match auto_cmd::run_auto(
                drive,
                auto_cmd::AutoArgs {
                    out,
                    overwrite,
                    online,
                    contact,
                    metadata,
                    cd_text,
                    pick,
                    release,
                    no_cover,
                    no_subchannel,
                    no_cue,
                    dry_run,
                    offset,
                    max_reads,
                    flac_level,
                    accuraterip_entry,
                    ctdb_response,
                    no_lookup: false,
                    delete_pcm_when_done: false,
                },
            ) {
                Ok(outcome) => {
                    print!("{}", outcome.text);
                    ExitCode::from(outcome.exit_code)
                }
                Err(failure) => {
                    eprintln!("error: {failure}");
                    ExitCode::from(read_test::exit_code(&failure))
                }
            }
        }
        Cmd::Subchannel {
            drive,
            out,
            overwrite,
        } => match subchannel_cmd::run_scan(&subchannel_cmd::ScanArgs {
            drive,
            out,
            overwrite,
        }) {
            Ok(text) => {
                print!("{text}");
                ExitCode::SUCCESS
            }
            Err(failure) => {
                eprintln!("error: {failure}");
                ExitCode::from(read_test::exit_code(&failure))
            }
        },
        Cmd::Eta { drive, no_scan } => match eta_cmd::run_eta(drive, !no_scan) {
            Ok(text) => {
                print!("{text}");
                ExitCode::SUCCESS
            }
            Err(failure) => {
                eprintln!("error: {failure}");
                ExitCode::from(read_test::exit_code(&failure))
            }
        },
        Cmd::SubchannelCheck { scan } => match subchannel_cmd::run_check(&scan) {
            Ok(text) => {
                print!("{text}");
                ExitCode::SUCCESS
            }
            Err(failure) => {
                eprintln!("error: {failure}");
                ExitCode::from(read_test::exit_code(&failure))
            }
        },
        Cmd::SubchannelProbe { drive } => match subchannel_cmd::run_probe(drive) {
            Ok(text) => {
                print!("{text}");
                ExitCode::SUCCESS
            }
            Err(failure) => {
                eprintln!("error: {failure}");
                ExitCode::from(read_test::exit_code(&failure))
            }
        },
        Cmd::CoverCheck { cover } => match cover_cmd::run_check(&cover) {
            Ok(text) => {
                print!("{text}");
                ExitCode::SUCCESS
            }
            Err(failure) => {
                eprintln!("error: {failure}");
                ExitCode::from(read_test::exit_code(&failure))
            }
        },
        Cmd::CoverFetch {
            metadata,
            contact,
            size,
            out,
            overwrite,
        } => {
            let contact = contact.or_else(|| std::env::var("FLACRIPPER_CONTACT").ok());
            let size = cover_art::Size::parse(&size).unwrap_or(cover_art::Size::P500);
            match cover_cmd::run_fetch(&cover_cmd::FetchArgs {
                metadata,
                contact,
                size,
                out,
                overwrite,
            }) {
                Ok(text) => {
                    print!("{text}");
                    ExitCode::SUCCESS
                }
                Err(failure) => {
                    eprintln!("error: {failure}");
                    ExitCode::from(read_test::exit_code(&failure))
                }
            }
        }
        Cmd::MusicbrainzId { drive } => match musicbrainz_cmd::run_ids(drive) {
            Ok(()) => ExitCode::SUCCESS,
            Err(failure) => {
                eprintln!("error: {failure}");
                ExitCode::from(read_test::exit_code(&failure))
            }
        },
        Cmd::MusicbrainzLookup {
            drive,
            response,
            contact,
            fuzzy,
            pick,
            out,
            overwrite,
        } => {
            let contact = if response.is_some() {
                None
            } else {
                contact.or_else(|| std::env::var("FLACRIPPER_CONTACT").ok())
            };
            match musicbrainz_cmd::run_lookup(&musicbrainz_cmd::LookupArgs {
                drive,
                response,
                contact,
                fuzzy,
                pick: pick.map(usize::from),
                out,
                overwrite,
            }) {
                Ok(text) => {
                    print!("{text}");
                    ExitCode::SUCCESS
                }
                Err(failure) => {
                    eprintln!("error: {failure}");
                    ExitCode::from(read_test::exit_code(&failure))
                }
            }
        }
        Cmd::CtdbCrc { flac } => match ctdb_cmd::run_disc_crc(&flac) {
            Ok(text) => {
                print!("{text}");
                ExitCode::SUCCESS
            }
            Err(failure) => {
                eprintln!("error: {failure}");
                ExitCode::from(read_test::exit_code(&failure))
            }
        },
        Cmd::CtdbCheck { log, response } => {
            match ctdb_cmd::run_check(&ctdb_cmd::CheckArgs { log, response }) {
                Ok(text) => {
                    print!("{text}");
                    ExitCode::SUCCESS
                }
                Err(failure) => {
                    eprintln!("error: {failure}");
                    ExitCode::from(read_test::exit_code(&failure))
                }
            }
        }
        Cmd::Encode {
            pcm,
            out,
            flac_level,
            overwrite,
        } => {
            let args = encode_cmd::EncodeArgs {
                pcm,
                out,
                level: flac_level,
                overwrite,
            };
            match encode_cmd::run(&args) {
                Ok(_) => ExitCode::SUCCESS,
                Err(failure) => {
                    eprintln!("error: {failure}");
                    ExitCode::from(read_test::exit_code(&failure))
                }
            }
        }
        Cmd::Enhance {
            album,
            profile,
            bits,
            out,
            overwrite,
            list_profiles: _,
        } => {
            // clap lets neither be missing unless the list was asked for.
            let (Some(album), Some(profile)) = (album, profile) else {
                print!("{}", enhance_cmd::run_list());
                return ExitCode::SUCCESS;
            };
            let bits = if bits == "16" {
                BitDepth::Sixteen
            } else {
                BitDepth::TwentyFour
            };
            match enhance_cmd::run(&enhance_cmd::EnhanceArgs {
                album,
                profile,
                bits,
                out,
                overwrite,
            }) {
                Ok(text) => {
                    print!("{text}");
                    ExitCode::SUCCESS
                }
                Err(failure) => {
                    eprintln!("error: {failure}");
                    ExitCode::from(read_test::exit_code(&failure))
                }
            }
        }
        Cmd::Rip {
            drive,
            track,
            all,
            out,
            overwrite,
            offset,
            max_reads,
            media,
            accuraterip_entry,
            ctdb_response,
            ctdb,
            metadata,
            cd_text,
            layout,
            cue,
            cover,
            subchannel,
            flac,
            flac_level,
            delete_pcm,
        } => {
            if layout.is_some() && metadata.is_none() && !cd_text {
                eprintln!("error: --layout only applies with --metadata or --cd-text");
                return ExitCode::from(EXIT_USAGE);
            }
            let args = rip_cmd::RipArgs {
                // Unused by --all, which sets it for each track.
                track: track.unwrap_or(0),
                out_dir: out,
                overwrite,
                offset,
                max_reads,
                media,
                entry: accuraterip_entry,
                ctdb_response,
                ctdb_lookup: ctdb,
                ctdb_downloaded: false,
                ctdb_note: None,
                metadata,
                cd_text,
                flat_layout: layout.as_deref() == Some("flat"),
                disc_dir: None,
                cue,
                cover,
                subchannel,
                flac: flac.then_some(rip_cmd::FlacArgs {
                    level: flac_level,
                    delete_pcm,
                }),
            };
            let result = if all {
                rip_cmd::run_all(drive, &args).map(|outcome| outcome.exit_code)
            } else {
                rip_cmd::run(drive, &args).map(|outcome| outcome.exit_code)
            };
            match result {
                Ok(code) => ExitCode::from(code),
                Err(failure) => {
                    eprintln!("error: {failure}");
                    ExitCode::from(read_test::exit_code(&failure))
                }
            }
        }
    }
}
