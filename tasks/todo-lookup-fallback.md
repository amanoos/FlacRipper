# Task List: lookup-fallback

Spec: `SPEC-lookup-fallback.md` · Plan: `tasks/plan-lookup-fallback.md`.
"Test" = `cargo test --workspace`; "Lint" = `cargo clippy --workspace --all-targets -- -D warnings` + `cargo fmt --all --check`; "Page" = `npm run typecheck`, `npm test`, `npm run build` in `frontend/` (check the script names in `package.json`). Every code task ends with Test + Lint green.

## Part 1: CTDB

- [x] **T1. CTDB metadata probe** (S)
  - Do: build the metadata URL (`metadata=default&type=json`); with your go-ahead, send one request for a disc whose table of contents is already in `reports/`; save the answer as a test fixture, free of anything personal.
  - Accept: the fixture shows source, artist, album and track names. If it does not, stop and report.
  - Verify: unit test for the exact URL; inspect the fixture.
  - Depends on: none. Files: `crates/ctdb/src/id.rs`, `crates/ctdb/tests/fixtures/`.

- [x] **T2a. Make the release ID optional** (M)
  - Accept: no behaviour change; `musicbrainz::Candidate` and `CandidateView` can lack a release ID; all existing tests pass.
  - Verify: Test + Page.
  - Depends on: none. Files: `crates/musicbrainz/src/answer.rs`, `crates/app-core/src/{ipc,names,musicbrainz_cmd}.rs`, `frontend/src/bridge.ts`.

- [x] **T2b. CTDB answer to album file** (M)
  - Accept: parses the fixture and hand-built cases (none, wrong track count, missing titles, compilation, truncated, hostile); a mapped candidate passes `parse_metadata`; `musicbrainz_release_id` is written only for a MusicBrainz result with a UUID.
  - Verify: Test.
  - Depends on: T1, T2a. Files: `crates/ctdb/src/{lib,metadata}.rs`, `crates/app-core/src/sources.rs`.

- [x] **T3. Source chain** (M)
  - Accept: every failure kind and an empty result move on; a usable MusicBrainz answer contacts nothing else; a saved answer sends nothing; all failing lists each reason; a CTDB draft can be swapped and a hand-edited file is kept.
  - Verify: fake-source tests.
  - Depends on: T2b. Files: `crates/app-core/src/{lib,sources,names}.rs`.

- [x] **T4. `auto` and command line** (M)
  - Accept: `--online` runs the chain; without it no request is possible; fallback candidates without a pick exit 2; `--pick ctdb:N` picks only from a saved, already shown CTDB list, else lists it and exits 2; the summary lists every host asked.
  - Verify: `auto_cmd` and CLI tests.
  - Depends on: T3. Files: `crates/app-core/src/auto_cmd.rs`, `crates/discovery-app/src/main.rs`, `crates/discovery-app/tests/cli.rs`.

- [x] **T5. Window shows fallback candidates** (M)
  - Accept: the lookup falls back by itself and each candidate shows its source; a single fallback candidate waits for a pick; `choose_names` takes `source`; no cover request without a release ID; no message says only "MusicBrainz" when another host was asked; `plan_lookup` lists all hosts; CTDB's User-Agent no longer says every request is made at the user's explicit request (`crates/ctdb-fetch`); CTDB times out at 20 s.
  - Verify: Test + Page.
  - Depends on: T3. Files: `crates/app-core/src/ipc.rs`, `frontend/src/{app,bridge}.ts`, `frontend/src/screens/names.ts`, `frontend/tests/`.

- [x] **T6. Try other sources, and CTDB docs** (M)
  - Accept: the button appears while a source is left, adds that source's candidates and keeps the earlier ones; the READMEs and `docs/ipc-protocol.md` name the new request.
  - Verify: Test + Page; in the window with a real disc (your go-ahead).
  - Depends on: T5. Files: `crates/app-core/src/ipc.rs`, `frontend/src/app.ts`, `README.md`, `desktop/package/README.txt`, `docs/ipc-protocol.md`.

### Checkpoint A
- [x] Test, Lint, Page green; CI green on the PR; you review before merge.

gnudb (formerly T7-T10) was removed on 2026-12-16; see the spec.
