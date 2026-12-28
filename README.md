# FlacRipper

A secure CD-to-FLAC ripper for Windows, written in Rust. It reads audio CDs through the drive's own SCSI interface (Windows SPTI), reads every sector at least twice with the drive's cache flushed between the reads, encodes to FLAC, decodes each file back to prove it holds exactly what was read, and writes a log that says what was and was not checked. It is a personal, non-commercial project built and tested on one reference drive.

Status: working end to end on the reference drive (HP HLDS DVDROM DUD1N, firmware MDM2, Windows 11). Every module has been reviewed against its spec, with the gaps each review accepted; what was and was not shown on real hardware is recorded per module in `docs/acceptance-*.md`.

## Contents

- [What it does](#what-it-does)
- [Using it](#using-it)
- [Building from source](#building-from-source)
- [Testing](#testing)
- [Where the files go](#where-the-files-go)
- [Network use](#network-use)
- [How the project is organised](#how-the-project-is-organised)
- [Limits worth knowing](#limits-worth-knowing)
- [License](#license)

## What it does

- **Reads securely.** Two flush-separated matching reads per sector, up to 8 reads for a questionable one; a sector that never agrees is reported, never papered over. The statuses `secure`, `uncertain` and `incomplete` are about the read, not about the audio.
- **Writes FLAC** with tags, an optional front cover, an optional CUE sheet, and an ISRC or catalogue number when the disc carries them. Every file is decoded again and compared before it is kept.
- **Names things from MusicBrainz** on request: the album, artist, track titles and the cover (from the Cover Art Archive), for the release you choose. When MusicBrainz cannot name a disc, the names are asked of the CUETools database (CTDB) instead.
- **Says only what it knows.** Every fact in a log carries its evidence state and its source. Nothing is called "verified" or "accurate" from encoding, repeat reads or a database alone. A match in the CUETools or AccurateRip database would be shown as a database match at a named offset, nothing more.
- **Stays read-only toward the drive.** The transport has an opcode allowlist: no write, erase, format, eject or firmware command can even be built. It runs as a normal user, with no administrator rights. The window's **Eject** button is separate from that transport: it asks Windows to open the tray (never while a rip runs) and touches nothing on the disc.
- **Keeps the network small.** The window sends one MusicBrainz lookup by itself when a disc is loaded, and one to CTDB only if that cannot name the disc (nothing if an answer is saved); the cover and everything else are sent only after you have seen the request and agreed. The command line sends nothing without `--online`.
- **Is portable.** No installer and nothing in your profile or the registry; unzip it anywhere and run it.

## Using it

There are two programs, built from the same engine:

- **`flacripper.exe`**, a small desktop window (WebView2). It shows the drive and the disc, looks up names, rips with live progress and a remaining-time estimate, and shows what happened to every track. Its page holds no ripping or status logic; everything it shows comes from the engine in fixed words.
- **`discovery.exe`**, the command-line tool: `probe`, `report`, `rip`, `auto` (one command for a whole disc), `cue`, `eta`, `subchannel`, and checks for metadata, covers, sub-channel scans and saved database answers. Run `discovery.exe --help`, or `discovery.exe <command> --help`.

### The window

1. Put an audio CD in the drive and start `flacripper.exe`. It shows the drive and the table of contents. To change discs, press **Eject**, swap the disc, close the tray and press **Look again**.
2. When a disc is loaded (at start-up, or after **Look again**) the window asks MusicBrainz for the album and track names by itself: one request, no account, key or setup. If the answer for this disc is already saved, nothing is sent. If MusicBrainz lists exactly one exact release its names are kept at once; with several (or only an approximate match) you choose the one that matches your disc, and a rip with no release chosen goes to an "Unknown Album" folder. If MusicBrainz knows nothing about the disc, a field appears to search by album name: pressing **Search** sends one request with the words you typed (all must be in the title, the last may be only its start) and the disc's track count, and choosing a result asks once more for that release's track list. If MusicBrainz fails or lists nothing, CTDB (`db.cue.tools`) is asked once with the disc's table of contents. Its releases show where they come from and are never chosen for you, and a release with no MusicBrainz ID gets no automatic cover. When MusicBrainz's releases are not the right one, **Try other sources** asks CTDB. If neither can be asked, **Look up names online** appears for trying again; it shows what would be sent and asks first. Whatever happened, the **MusicBrainz release address** field under the names takes the address of a release you found on musicbrainz.org (or just its ID): **Look up this release** sends one request for that release alone (only its ID leaves the program) and shows it, marked approximate, and **Use this release** keeps it as the disc's names if its discs fit this one (it says so, with both track counts, if not).
3. As soon as a release is chosen (by you, or by itself when there is one exact match) the window asks the Cover Art Archive for its front cover and shows it before ripping; nothing is sent if a cover is already saved. If that request fails, **Get the cover now** appears for trying again; it shows the request and asks first. The rip then uses that cover as it is and sends no second request. You can also drop your own JPEG or PNG (up to 5 MB) on the window to use it as the cover, at any time before ripping; nothing is sent.
4. Press **Rip this disc**. If it would still need to fetch the cover it asks first, the same way. You can switch the cover, the CUE sheet and the sub-channel scan (pre-gaps and ISRCs) on or off.
5. Watch the progress; **Cancel** stops at the next safe point and marks anything unfinished as partial. A track that cannot be read is given up on after 30 minutes and the rip goes on with the next one (a whole disc is given 10 hours); the result screen lists the tracks that failed and why. The result screen lists every track, where the files are, and what was and was not checked, followed by a rip activity report: for each track its length, how long reading took, the read speed (as a CD multiple), how long the FLAC file and its check took, the number of re-reads, and the FLAC file's size next to the audio it holds, with a total row.

### A processed copy

**Export with a sound profile**, further down in the window, makes a second copy of a disc you have ripped with its sound changed: a little gain and equalising, from one of three built-in profiles or your own. The copy goes to an `Enhanced` folder of its own, in 24 or 16 bits, and its tags say that it was processed. The ripped files are only read, never changed. 24 bits keep the precision of the processing; they add no detail that was not on the CD. See `docs/enhanced-flac.md`.

### The command line

```
discovery.exe auto --drive G: --dry-run
discovery.exe auto --drive G: --out D:\Rips --online
discovery.exe eta --drive G:
discovery.exe enhance --album "D:\Rips\Artist\1999 - Album" --profile warm
```

`--dry-run` reads only the table of contents and prints the plan. `auto` without `--online` never touches the network; names then come from `--metadata FILE` or `--cd-text`, and with neither the files get plain `trackNN` names. `--release ADDRESS` (with `--online`) names the disc from one MusicBrainz release you picked yourself. It stops at the first thing that needs you (several MusicBrainz candidates, names from CTDB, output that already exists) and exits with a code that says so. See `docs/workflow.md`.

## Building from source

### Requirements

- **Windows 10 or 11, 64-bit.** The drive access is Windows-only (SPTI), so the project builds and runs on Windows.
- **Rust**, through [rustup](https://rustup.rs/). `rust-toolchain.toml` selects the stable toolchain with `rustfmt` and `clippy`. The default Windows target is `x86_64-pc-windows-msvc`, which needs the Visual Studio **Build Tools** with the "Desktop development with C++" workload (rustup offers to explain this on first install).
- **Node.js and npm**, only to build the window's page (`frontend/`). It is built with esbuild and tested with Vitest; Node 24 was used. Without a built page, `cargo build --workspace` still works and the window shows a stand-in page that says the page was not built.
- **The WebView2 Runtime** to *run* the window. It is part of Windows 11 and of current Microsoft Edge; install the Evergreen runtime from Microsoft otherwise. It is not needed to build.
- An optical drive and an audio CD, only to rip or to run the hardware tests.

### Build

```
git clone https://github.com/amanoos/FlacRipper.git
cd FlacRipper

npm --prefix frontend install
npm --prefix frontend run build

cargo build --release -p desktop -p discovery-app
```

The programs are `target\release\flacripper.exe` and `target\release\discovery.exe`. Build the page *before* the executables: the window carries the built page inside the executable. For everything else, `cargo build --workspace` builds every crate.

### Make the portable package

```
powershell -ExecutionPolicy Bypass -File scripts\package.ps1
```

It installs the page's dependencies if needed, builds and tests the page, builds the release executables, and writes `dist\FlacRipper-<version>\` and `dist\FlacRipper-<version>.zip` containing both executables, a README, `check-this-pc.ps1` (a start-up check for another PC) and SHA-256 sums. Add `-Force` to replace a package of the same version. It writes only under `dist\`, which is git-ignored.

## Testing

```
cargo test --workspace
cargo clippy --workspace --all-targets -- -D warnings
cargo fmt --all -- --check

npm --prefix frontend test
npm --prefix frontend run lint
```

The tests that need a real drive and disc are `#[ignore]` and behind a `hardware` feature, so they never run in an ordinary build. They only read from the drive. With a disc in the drive:

```
cargo test --workspace --exclude offset-fetch --features hardware --no-fail-fast -- --ignored --test-threads=1
```

(`offset-fetch`'s ignored test needs a saved copy of a web page and is left out.)

## Where the files go

**The program's own files** stay in the folder that holds `flacripper.exe` (found from the executable's own path, so a shortcut's "start in" setting cannot move them). Nothing is passed on the command line.

| File | What it is |
|---|---|
| `settings.json` | the output folder and, if you enter one, your own contact; made when you first save a setting |
| `drives.json` | the profile of your optical drives, built the first time the program starts (what each drive reports about itself, and an optional read offset you set) |
| `sound-profiles\` | your own sound profiles for the processed copy, if you make this folder |
| `history.json` | per-drive speed numbers for the time estimate (numbers only) |
| `WebView2Data\` | the window's cache |
| `error.txt` | why the window could not start, only if it could not |
| `Rips\` | the default output folder |

To move the program, copy the whole folder. Delete `settings.json` before giving the folder to anyone if you entered a contact.

**Your rips** go under the output folder (`Rips\` by default; change it in Settings or with `--out`). Each disc gets its own folder, made before anything is written into it:

```
<output>\<Artist>\<Year> - <Album>\            one disc
<output>\<Artist>\<Year> - <Album>\Disc 2\     a disc of a multi-disc album
<output>\Unknown Album - <disc id>\            no names known
```

Names are made valid for Windows (illegal characters become `_`, trailing dots and spaces go, long names are cut). Everything made for the disc goes in that folder: the FLAC files, the CUE sheet, the per-track rip logs (`.rip.json` and `.rip.md`), the sub-channel scan, the cover, and the disc summary. Only what a lookup found (`album-<id>.json`, `musicbrainz-<id>.json`, `ctdb-metadata-<id>.xml`) stays directly in the output folder. Nothing is ever replaced silently: if output already exists, the run stops and says so.

## Network use

In the window: one MusicBrainz lookup goes out by itself when a disc is loaded, and the cover lookup only after you confirm it. The window talks only to `musicbrainz.org` (disc lookup, and the one release you name by its address), `db.cue.tools` (names, only when MusicBrainz cannot give them or you ask) and `coverartarchive.org` (cover, which may redirect to `archive.org`). The command line sends nothing unless you ask for it: `--online` for those three, `rip --ctdb` for one lookup at `db.cue.tools` (the CUETools database, sent only the table of contents), and `report --online-lookups` to fetch the drive-offset list from `accuraterip.com`. None of them needs an account or a key. MusicBrainz asks every program to identify itself, so each request carries the program's name and version and this project's web page in its User-Agent, and nothing else about you. In Settings (or with `--contact`, or `FLACRIPPER_CONTACT`) you can enter a contact of your own to be sent instead; it is stored only in `settings.json`, never in a rip log, a summary or an output folder. MusicBrainz data is used for personal, non-commercial purposes only.

## How the project is organised

- `crates/`: one crate per module (the drive transport, drive discovery, secure reading, FLAC output, metadata, CUE sheets, sub-channel, cover art, the MusicBrainz and database modules, the workflow, and `app-core`, the engine shared by both programs). `unsafe` appears only in `mmc-transport`.
- `desktop/`: the window host (wry and tao); `desktop/package/` holds the files that go in the zip.
- `frontend/`: the page (TypeScript, esbuild, Vitest).
- `scripts/package.ps1`: the packaging script.
- `docs/Secure_CD_to_FLAC_Ripper_PRD.md`: the product requirements.
- `SPEC.md` and `SPEC-<module>.md`: the capability map and one spec per module.
- `tasks/todo.md`: the task list and the checkpoints, with what was accepted as not demonstrated.
- `docs/acceptance-<module>.md`: what was run, on what, and what was not shown.
- `docs/prd-17-decisions.md`: what the evidence says about the PRD's open drive questions (offset, cache, C2, Accurate Stream, and so on).
- `docs/rip-log-schema.md`, `docs/drive-capability-report-schema.md`, `docs/disc-summary-schema.md`, `docs/ipc-protocol.md`: the file formats and the window's protocol.
- `docs/enhanced-flac.md`: the processed copy, its tags and the sound profile format.
- `docs/workflow.md`, `docs/desktop-ui.md`, `docs/drive-profile.md`, `docs/cue-sheet.md`, `docs/cover-art.md`, `docs/eta.md`: how the main parts behave.

## Limits worth knowing

- **One reference drive.** The validated read offset (+6) is recorded for that unit only, and it cannot be applied to a disc's last track because the drive cannot read into the lead-out, so rips use the drive's native alignment unless you pass `--offset`.
- **AccurateRip lookups are not built** and will not be until AccurateRip's permission is in hand. CTDB and MusicBrainz are used on request, for personal use.
- Cache behaviour, C2 reliability and Accurate Stream are recorded as unknown, not as absent.
- The program is not code-signed, so Windows may warn the first time you run it.
- It rips one disc at a time.

## License

MIT. See `LICENSE`.
