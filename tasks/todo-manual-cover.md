# Task List: manual-cover

Spec: `SPEC-manual-cover.md`. Plan: `tasks/plan-manual-cover.md`. Tests first for T2–T6.

- [x] **T1. Drop reaches the host** (S, `desktop/src/main.rs`; hand check 2026-12-07: PNG, JPEG and PDF paths received, page stayed put)
  - Acceptance: `with_drag_drop_handler` receives the real path of a dropped file; the window does not navigate away, for pictures and other files.
  - Verify: build, drop a file by hand, check the logged path.
  - Depends on: none.
- [x] **T2. Rip uses a stored cover without names** (S, `app-core/src/auto_cmd.rs`, `ipc.rs`)
  - Acceptance: the cover step picks up this disc's stored cover with no metadata and sends nothing; `plan_rip` says so; another disc's cover is still ignored.
  - Verify: `cargo test -p app-core` with the fake disc.
  - Depends on: none.

**Checkpoint A**

- [ ] **T3. Engine: check, stage, store** (M, new `app-core/src/cover_store.rs`, `cover_view.rs`)
  - Acceptance: one JPEG/PNG up to 5 MB is staged and stored by its real type, leaving exactly one cover file; GIF, text, truncated, oversize, two files and a folder are refused with nothing written; display limit is 5 MB.
  - Verify: unit tests on temp folders.
  - Depends on: none.
- [ ] **T4. Drop to cover, end to end** (M, `ipc.rs`, `desktop/src/main.rs`, `frontend/src/app.ts`, `screens/cover.ts`, `bridge.ts`)
  - Acceptance: a drop with a disc read shows "Your own picture, used as the cover. Nothing was sent." with type, size and dimensions; the panel shows the drop line with or without names; drops during a rip are refused; a late `fetch_cover` does not overwrite it.
  - Verify: IPC tests with the fake backend, `frontend/tests/rip-flow.test.ts`, one hand drop.
  - Depends on: T1, T3.

**Checkpoint B**

- [ ] **T5. Replace and remove** (M, `cover_store.rs`, `ipc.rs`, `screens/cover.ts`, `app.ts`)
  - Acceptance: a stored cover is replaced only after old and new are shown and confirmed; **Remove this picture** deletes only this disc's cover and requests nothing; both refused during a rip and after the disc changed.
  - Verify: Rust and frontend tests (JPEG→PNG and PNG→JPEG).
  - Depends on: T4.
- [ ] **T6. Picture follows the names** (S, `ipc.rs` `choose_names` / `choose_found`, `names.rs`)
  - Acceptance: a cover in `Unknown Album - <tag>` moves to the named folder and no lookup is sent; an existing cover in the named folder stays.
  - Verify: Rust tests.
  - Depends on: T3.
- [ ] **T7. Docs and hand check** (S, `docs/desktop-ui.md`, `docs/ipc-protocol.md`, `docs/cover-art.md`, `README.md`, `desktop/package/README.txt`)
  - Acceptance: new messages and behavior documented; hand check recorded (drop, replace, remove, rip with and without names, a file near 5 MB); outcome folded into `SPEC-cover-art.md` and `SPEC-desktop-ui.md`; delta marked implemented.
  - Verify: full checks plus the hand check.
  - Depends on: T5, T6.

**Checkpoint C: done**
