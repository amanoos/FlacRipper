# Spec: `workflow` (Deliverable B, tenth module): one command for a whole disc

**Depends on:** every earlier module (drive-discovery, secure-rip, flac-output, accuraterip, ctdb, metadata, cue, musicbrainz, cover-art, subchannel) · **PRD:** section 3 "Primary workflow", 11.6 user-facing result states, 12 defaults, Milestone 5 exit gate ("a disc can be identified, ripped, tagged, verified where possible, and audited") and the base for Milestone 6 (the UI must call one thing, not twelve) · **Status:** draft, needs your decisions (see Open Questions)

## Objective
Today a full rip is a chain of commands the user runs by hand: `musicbrainz-lookup`, `cover-fetch`, `subchannel`, `rip --all --flac --metadata --cover --subchannel --cue`, then `check` / `ctdb-check`. `discovery auto --drive G: --out DIR --contact ...` runs that chain in a fixed order, stops at the first thing that needs a person, and ends with one plain summary of the disc using the PRD 11.6 result states. It adds no new reading or network method: it calls the code that exists.

Success looks like: one command on the DUD1N test disc produces the album folder (FLACs with tags and cover, CUE sheet, rip logs) plus a disc summary file, with the same bytes the separate commands would have produced, and a re-run does not repeat finished work or overwrite anything.

## Assumptions
1. Command line only; the UI (Milestone 6) is a later spec and will call this module's library, so the work lives in a library crate, not in `main.rs`.
2. Network use stays opt-in and visible: without `--online` nothing touches the network (the disc-ID, scan and rip steps run; a metadata file or CD-Text must supply the names). With `--online` the MusicBrainz and Cover Art Archive requests are made, each printed before it is sent. Running the command with `--online` is the owner's consent for those listed requests of that disc and no others; AccurateRip lookups are not included (held, Part B). CTDB is included only if you say so (Open Question 3).
3. The contact string for MusicBrainz is supplied at run time (`--contact` or `FLACRIPPER_CONTACT`) and is never written to any file, as today.
4. The tool stays read-only toward the disc and the drive (no eject, no write commands, no administrator rights).

## Commands
```
Build:  cargo build --release -p discovery-app
Test:   cargo test --workspace
Lint:   cargo clippy --workspace --all-targets -- -D warnings ; cargo fmt --all --check
Run:    discovery auto --drive G: --out DIR [--online --contact "..."] [--metadata album.json | --cd-text]
                       [--pick N] [--no-cover] [--no-subchannel] [--no-cue] [--dry-run] [--overwrite]
```
`--dry-run` prints the plan (steps, the files it would write, the requests it would send) and reads only the table of contents.

## Behavior
1. **Plan first, checked before any sector is read.** The steps run in this order, each skipped with a stated reason if its input is not available: table of contents and disc type (data-track discs are refused as in `musicbrainz`); metadata (file, CD-Text, or MusicBrainz lookup); cover (`cover-fetch` of the picked release); sub-channel scan; offset check (a validated offset for the drive, else the run stops as `rip` does today); rip of all audio tracks with FLAC, cover, scan and CUE; offline checks against files already on disk (`check`, `ctdb-check`) when a saved database answer is in the folder.
2. **Never guesses.** More than one MusicBrainz candidate and no `--pick`: the run stops after the lookup and lists them (exit code 2), writing nothing else. A scan that cannot be used (probe fails) is reported and the run continues without it; any other step that fails stops the run, with what was already finished left in place and listed.
3. **Idempotent.** A step whose output exists and is valid is reported as done and skipped; an existing file is never replaced without `--overwrite`, checked up front.
4. **Disc summary.** `<album folder>/disc-summary.json` (own schema 1.0, validated, `deny_unknown_fields`) and a `.md` twin: the steps taken, skipped and why, the requests made (URL host and purpose, never the contact), per-track result state, and the output paths. Every fact keeps its evidence state and source, as in the rip log.
5. **Result states (PRD 11.6), derived by fixed rules from the per-track rip logs, never chosen by hand:**
   - *Needs Attention*: any track `uncertain` or `incomplete`, a failed output, or a cancelled run.
   - *Recovered, unverified*: any track `secure_after_retries` and none worse.
   - *Securely extracted, not database verified*: all tracks `secure` and no confirming database answer.
   - *Accurately verified*: see Open Question 1.
   - *Failed*: no usable output.
   The summary states in words that a missing database match is not a defect (PRD 11.6).
6. **Exit codes** as `rip --all` today (0 all secure, non-zero otherwise), plus 2 for "needs your choice" (candidate list, existing output).
7. **Cancel** (Ctrl+C) leaves partial outputs marked as partial, as `rip` does, and writes the summary with what was done.

## Project Structure
```
crates/workflow/                       new library crate (no unsafe): step plan, step runner with injectable steps, state rules, summary model, validator
crates/workflow/src/{lib,plan,run,state,summary}.rs
crates/workflow/tests/                 plan order, skips, idempotence, state rules, summary round trip (all with fake steps)
crates/discovery-app/src/{auto_cmd,main}.rs     argument handling and the real steps (thin glue over the existing *_cmd functions)
docs/workflow.md, docs/disc-summary-schema.md, docs/acceptance-workflow.md
```
No new third-party dependency is expected.

## Code Style
Same as the other crates: small pure functions, typed errors, steps behind a trait so tests run with no drive and no network.

```rust
pub trait Step { fn name(&self) -> &'static str; fn run(&mut self, ctx: &mut Context) -> StepOutcome; }
pub enum StepOutcome { Done(Vec<PathBuf>), Skipped(String), NeedsChoice(String), Failed(String) }
pub fn disc_state(tracks: &[TrackStatus], confirmations: &Confirmations) -> DiscState;
```

## Testing Strategy
Unit and fake-step tests for: step order and skip reasons; stop-on-choice; idempotent re-run; no network call without `--online` (the fetcher fake panics); contact never in the summary; state rules for every combination of track statuses; summary validator (unknown fields, wrong state for the track statuses, evidence states). Then one hardware run on the second test disc (`--online`, with your go-ahead for the live requests) compared byte for byte with the separate commands' output, recorded in `docs/acceptance-workflow.md`.

## Boundaries
- **Always:** tests first; validate everything read from disk or the network; print every network request before sending it; keep the schemas strict.
- **Ask first:** new dependencies; the summary schema (this spec proposes it); any change to the rip log schema; any request beyond MusicBrainz and Cover Art Archive; each live run on a disc.
- **Never:** write to the disc or drive, store the contact, call a result "verified" or "accurate" from repeat reads or a database alone, replace files without `--overwrite`, send a request not listed in the plan.

## Success Criteria
1. `--dry-run` shows the plan and reads only the table of contents.
2. Without `--online` no network function is reachable (tested).
3. A run with a metadata file, offline, produces the same folder as the separate commands (byte for byte except timestamps).
4. Several candidates without `--pick` stops with exit code 2 and writes nothing.
5. Re-running on a finished folder changes nothing.
6. The disc state follows the rules in Behavior 5 for every combination (table test).
7. The summary validates and holds no contact string.
8. Lint, format, whole workspace tests pass; hardware run recorded.

## Open Questions
1. **"Accurately verified".** The PRD names this state, but your standing rule is that the tool never calls anything verified or accurate from a database alone. Proposal: the state exists but is reachable only when an AccurateRip or CTDB answer matches the ripped tracks **and** the offset in use is validated (as the DUD1N's +6 is); it is worded "matches a database entry", never "accurate". Until AccurateRip Part B exists only CTDB, from a saved answer, can reach it. Alternative: keep the top state as "Securely extracted" and show database matches only as a separate line.
2. **Where the summary goes:** inside the album folder (proposed), or next to `--out`.
3. **CTDB online:** include the live CTDB fetch under `--online` (it exists as `ctdb-fetch`), or keep it a separate command. Proposed: separate, so `--online` means exactly MusicBrainz and Cover Art Archive.
4. **Multi-disc** (`--all` over several drives or discs) is out of scope for the first version. Proposed: out.
