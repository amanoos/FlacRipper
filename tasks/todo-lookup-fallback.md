# Task List: lookup-fallback

Spec: `SPEC-lookup-fallback.md` · Plan: `tasks/plan-lookup-fallback.md`.
"Test" = `cargo test --workspace`; "Lint" = `cargo clippy --workspace --all-targets -- -D warnings` + `cargo fmt --all --check`; "Page" = `npm run typecheck`, `npm test`, `npm run build` in `frontend/` (check the script names in `package.json`). Every code task ends with Test + Lint green.

## Part 1: CTDB

- [ ] **T1. CTDB metadata probe** (S)
  - Do: build the metadata URL (`metadata=default&type=json`); with your go-ahead, send one request for a disc whose table of contents is already in `reports/`; save the answer as a test fixture, free of anything personal.
  - Accept: the fixture shows source, artist, album and track names. If it does not, stop and report.
  - Verify: unit test for the exact URL; inspect the fixture.
  - Depends on: none. Files: `crates/ctdb/src/id.rs`, `crates/ctdb/tests/fixtures/`.

- [x] **T2a. Make the release ID optional** (M)
  - Accept: no behaviour change; `musicbrainz::Candidate` and `CandidateView` can lack a release ID; all existing tests pass.
  - Verify: Test + Page.
  - Depends on: none. Files: `crates/musicbrainz/src/answer.rs`, `crates/app-core/src/{ipc,names,musicbrainz_cmd}.rs`, `frontend/src/bridge.ts`.

- [ ] **T2b. CTDB answer to album file** (M)
  - Accept: parses the fixture and hand-built cases (none, wrong track count, missing titles, compilation, truncated, hostile); a mapped candidate passes `parse_metadata`; `musicbrainz_release_id` is written only for a MusicBrainz result with a UUID.
  - Verify: Test.
  - Depends on: T1, T2a. Files: `crates/ctdb/src/{lib,metadata}.rs`, `crates/app-core/src/sources.rs`.

- [ ] **T3. Source chain** (M)
  - Accept: every failure kind and an empty result move on; a usable MusicBrainz answer contacts nothing else; a saved answer sends nothing; all failing lists each reason; a CTDB draft can be swapped and a hand-edited file is kept.
  - Verify: fake-source tests.
  - Depends on: T2b. Files: `crates/app-core/src/{lib,sources,names}.rs`.

- [ ] **T4. `auto` and command line** (M)
  - Accept: `--online` runs the chain; without it no request is possible; fallback candidates without a pick exit 2; `--pick ctdb:N` picks only from a saved, already shown CTDB list, else lists it and exits 2; the summary lists every host asked.
  - Verify: `auto_cmd` and CLI tests.
  - Depends on: T3. Files: `crates/app-core/src/auto_cmd.rs`, `crates/discovery-app/src/main.rs`, `crates/discovery-app/tests/cli.rs`.

- [ ] **T5. Window shows fallback candidates** (M)
  - Accept: the lookup falls back by itself and each candidate shows its source; a single fallback candidate waits for a pick; `choose_names` takes `source`; no cover request without a release ID; no message says only "MusicBrainz" when another host was asked; `plan_lookup` lists all hosts; CTDB's User-Agent no longer says every request is made at the user's explicit request (`crates/ctdb-fetch`); CTDB times out at 20 s.
  - Verify: Test + Page.
  - Depends on: T3. Files: `crates/app-core/src/ipc.rs`, `frontend/src/{app,bridge}.ts`, `frontend/src/screens/names.ts`, `frontend/tests/`.

- [ ] **T6. Try other sources, and CTDB docs** (M)
  - Accept: the button appears while a source is left, adds that source's candidates and keeps the earlier ones (gnudb does not count while no email is set); the READMEs and `docs/ipc-protocol.md` name the new request.
  - Verify: Test + Page; in the window with a real disc (your go-ahead).
  - Depends on: T5. Files: `crates/app-core/src/ipc.rs`, `frontend/src/app.ts`, `README.md`, `desktop/package/README.txt`, `docs/ipc-protocol.md`.

### Checkpoint A
- [ ] Test, Lint, Page green; CI green on the PR; you review before merge.

## Part 2: gnudb

- [ ] **T7. gnudb probe, parser and fetch** (M)
  - Do: with your go-ahead and email, one `query` and one `read` by POST; keep the answers as fixtures with the address absent.
  - Accept: parses codes 200, 210, 211, 202 and errors, joined `TTITLE` lines, `Artist / Title`, non-UTF-8, wrong track count; fetch refuses other hosts and redirects; errors never contain the request body.
  - Verify: Test (local server for fetch).
  - Depends on: T3. Files: `crates/gnudb/`, `crates/gnudb-fetch/`, `Cargo.toml`.

- [ ] **T8. gnudb email setting** (M)
  - Accept: empty by default; stored only in `settings.json`; control characters and non-addresses refused; settings files without it still load; `--gnudb-email` and `FLACRIPPER_GNUDB_EMAIL` work.
  - Verify: Test + Page.
  - Depends on: T7. Files: `crates/app-core/src/{settings,ipc}.rs`, `frontend/src/screens/names.ts`, `crates/discovery-app/src/main.rs`.

- [ ] **T9. gnudb in the chain** (M)
  - Accept: skipped with a reason and nothing sent while no email is set; `read` only for a pick, with `confirmed:true` in the window; `hello` user and host come from the entered address; a marker email appears in the request body and nowhere else (output, errors, files, request lists, summary).
  - Verify: Test + Page.
  - Depends on: T8. Files: `crates/app-core/src/{sources,auto_cmd,ipc}.rs`, `frontend/src/app.ts`.

- [ ] **T10. Docs and hand check** (S)
  - Accept: READMEs, `docs/ipc-protocol.md`, `docs/workflow.md` and a new acceptance note describe all hosts and the setting; spec success criteria 1-7 checked one by one; spec marked implemented.
  - Verify: hand run in the window on a real disc (your go-ahead).
  - Depends on: T9. Files: `README.md`, `desktop/package/README.txt`, `docs/`, `SPEC-lookup-fallback.md`.

### Checkpoint B
- [ ] Test, Lint, Page green; CI green on the PR; you review before merge.
