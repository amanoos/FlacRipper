# Implementation Plan: lookup-fallback

Source spec: `SPEC-lookup-fallback.md` (approved 2026-12-16, all recommendations). Tasks: `tasks/todo-lookup-fallback.md`.

## Overview
When MusicBrainz cannot name a disc, ask CTDB's metadata lookup, then gnudb. Candidates show their source and wait for the user's pick. CTDB ships first and is useful alone; gnudb follows.

## Architecture decisions
- **Live answers before parsers.** Neither format is known. Each provider starts with one approved request whose answer becomes the fixture. CTDB is first because it is the largest unknown.
- **Parser crates stay pure and independent.** `ctdb` and `gnudb` return their own structs. `app-core` maps them to one candidate type carrying `source`, `provider` and an index within that source.
- **Release ID becomes optional** in `musicbrainz::Candidate` and `CandidateView`, so `album_file` can leave `musicbrainz_release_id` out.
- **One chain, in `app-core`**, with the network injected. The window, `auto` and "Try other sources" all call it.
- **A pick names its source** (`--pick ctdb:2`, `choose_names {drive, source, index}`).
- **Saved answers** are `ctdb-metadata-<tag>.json|xml` and `gnudb-query-<tag>.txt` / `gnudb-read-<tag>-<category>-<id>.txt`, so CDDB ID collisions cannot mix discs.
- **gnudb gets its own `gnudb-fetch` crate**: POST, host guard, and errors that never carry the body.
- **Branch and PR**, one for CTDB (T1-T6) and one for gnudb (T7-T10), so CI runs on each.

## Order and dependencies
```
T1 CTDB probe ─┐
T2a optional ID ┴> T2b parser + mapping ─> T3 chain ─┬─> T4 auto + CLI
                                                  └─> T5 window ─> T6 Try other sources
T3 ─> T7 gnudb probe + crates ─> T8 email setting ─> T9 gnudb in chain ─> T10 docs + hand check
```
The README and the zip's README change in the same PR as the host they name (T6 for CTDB, T10 for gnudb).

## Risks
| Risk | Impact | Mitigation |
|---|---|---|
| CTDB metadata is down, or has no track titles | High | T1 first. Stop and report; then gnudb moves ahead of CTDB (spec change, your call) |
| `type=json` is unusable and the XML needs a library | Medium | Ask before adding one |
| gnudb refuses the program or the email | Medium | T7 probe; registering by email is your step |
| gnudb `read` does not accept POST | Medium | T7 checks it. If only GET works, stop: the contact would sit in the URL, against the spec |
| `settings.json` with a new key is refused by an older copy (strict reader) | Low | Write the key only when set; note it in docs |
| A disc loaded waits up to 60 s across three sources | Low | 15 s fallback timeouts; the window names the host being asked |

## Needs you
- A go-ahead for each live request (T1, T7, T10).
- For T7: the email address to send to gnudb, typed at run time, never committed.
