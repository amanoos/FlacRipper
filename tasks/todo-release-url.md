# Task List: release-url

Spec: `SPEC-release-url.md` · Plan: `tasks/plan-release-url.md`.
"Test" = `cargo test --workspace`; "Lint" = `cargo clippy --workspace --all-targets -- -D warnings` + `cargo fmt --all --check`; "Page" = `npm run lint`, `npm test`, `npm run build` in `frontend/`. Every code task ends with Test + Lint green.

- [x] **T1. Parse a release address** (S)
  - Accept: `release_id_from_address(text)` returns the lower-case 36-character ID for the full address (with or without trailing path, query or fragment), and for a bare ID, ignoring surrounding spaces; refuses a release-group address and another host with their own sentences, and everything else with the accepted forms; refuses `userinfo@`, ports, encoded slashes, two IDs, `http://`, control characters.
  - Verify: Test (table of accepted and hostile inputs).
  - Depends on: none. Files: `crates/musicbrainz/src/url.rs`, `crates/musicbrainz/src/lib.rs`.

- [x] **T2. Look up and choose a release by ID** (M)
  - Accept: `names::lookup_release` sends one request (the `release_url` for the ID, contact in the header only) or reads the saved answer, saves `musicbrainz-release-<id>.json`, and returns an approximate candidate; a wrong track count is refused with both counts; a 404 and other failures give a clear message and save nothing; `names::choose_release` writes the draft from the saved answer with no request and never replaces a hand-edited file.
  - Verify: Test (fake fetch).
  - Depends on: T1. Files: `crates/app-core/src/names.rs`, `crates/musicbrainz/src/answer.rs`.

- [x] **T3. Window messages** (M)
  - Accept: `lookup_release` refused unless `confirmed:true` and `text` is 1 to 300 characters; returns `{candidates:[one], notes}` in the `lookup` shape; `choose_release` writes the draft and returns the `choose_names` shape; refusals reach the page as messages; `docs/ipc-protocol.md` names both.
  - Verify: Test (`ipc` fake backend and real-backend plan).
  - Depends on: T2. Files: `crates/app-core/src/ipc.rs`, `docs/ipc-protocol.md`.

- [x] **T4. Page: the address field** (M)
  - Accept: "MusicBrainz release address" and **Look up this release** appear in every names step (with candidates, none, or after an error), with a note saying what is sent; the result is one candidate "From MusicBrainz (by address)", marked approximate, not kept by itself; **Use this release** calls `choose_release` and shows the names and the cover step as other picks do; refusals are shown.
  - Verify: Page (page tests for each state).
  - Depends on: T3. Files: `frontend/src/app.ts`, `frontend/src/bridge.ts`, `frontend/src/screens/names.ts`, `frontend/tests/`.

- [ ] **T5. `auto --release`** (M)
  - Accept: with `--online`, the names step uses that release instead of the lookups; a refusal stops with exit code 2 and the reason; a hand-edited album file is not replaced; the summary and dry-run plan list `musicbrainz.org` (release lookup); `--release` without `--online` is refused.
  - Verify: `auto_cmd` and CLI tests.
  - Depends on: T2. Files: `crates/app-core/src/auto_cmd.rs`, `crates/discovery-app/src/main.rs`, `crates/discovery-app/tests/cli.rs`.

- [ ] **T6. Docs and hand check** (S)
  - Accept: `README.md`, `desktop/package/README.txt`, `docs/workflow.md`, `docs/musicbrainz.md` and an acceptance note describe the field and the flag; spec success criteria 1-7 checked one by one; spec marked implemented.
  - Verify: hand run in the window with a real disc (your go-ahead for its one request).
  - Depends on: T3, T4, T5. Files: `README.md`, `desktop/package/README.txt`, `docs/`, `SPEC-release-url.md`.

### Checkpoint
- [ ] Test, Lint, Page green; CI green on the PR; you review before merge.
