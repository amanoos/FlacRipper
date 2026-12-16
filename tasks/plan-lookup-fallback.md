# Implementation Plan: lookup-fallback

Source spec: `SPEC-lookup-fallback.md` (approved 2026-12-16, all recommendations). Tasks: `tasks/todo-lookup-fallback.md`.

## Overview
When MusicBrainz cannot name a disc, ask CTDB's metadata lookup. Candidates show their source and wait for the user's pick.

## Architecture decisions
- **Live answers before parsers.** The format is not documented, so the provider starts with one approved request whose answer becomes the fixture.
- **Parser crates stay pure and independent.** `ctdb` returns its own structs. `app-core` maps them to one candidate type carrying `source`, `provider` and an index within that source.
- **Release ID becomes optional** in `musicbrainz::Candidate` and `CandidateView`, so `album_file` can leave `musicbrainz_release_id` out.
- **One chain, in `app-core`**, with the network injected. The window, `auto` and "Try other sources" all call it.
- **A pick names its source** (`--pick ctdb:2`, `choose_names {drive, source, index}`).
- **Saved answers** are `ctdb-metadata-<tag>.xml`.
- **Branch and PR** for CTDB (T1-T6). gnudb (T7-T10) was removed on 2026-12-16; see the spec.

## Order and dependencies
```
T1 CTDB probe ─┐
T2a optional ID ┴> T2b parser + mapping ─> T3 chain ─┬─> T4 auto + CLI
                                                  └─> T5 window ─> T6 Try other sources
```
The README and the zip's README change in the same PR as the host they name (T6).

## Risks
| Risk | Impact | Mitigation |
|---|---|---|
| CTDB metadata is down, or has no track titles | High | T1 first. Stop and report; rethink the sources (spec change, your call) |
| `type=json` is unusable and the XML needs a library | Medium | Ask before adding one |
| `settings.json` with a new key is refused by an older copy (strict reader) | Low | Write the key only when set; note it in docs |
| A disc loaded waits up to 60 s across both sources | Low | 15 s fallback timeouts; the window names the host being asked |

## Needs you
- A go-ahead for each live request (T1).
