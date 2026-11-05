# Acceptance: `workflow` (`discovery auto`)

Spec: `SPEC-workflow.md`. Status of the spec's success criteria. "Tests" means the fake-port tests in `crates/workflow/tests/` and `crates/discovery-app/src/auto_cmd.rs`; nothing in this table has been run on a full disc yet unless it says so.

| # | Criterion | Result |
|---|---|---|
| 1 | `--dry-run` shows the plan and reads only the table of contents | Pass: test (one TOC read, no request, scan or rip) and a hardware dry run on the 16-track disc in the DUD1N (plan printed, no request sent) |
| 2 | Without `--online` no network function is reachable | Pass by test: an offline run with a metadata file makes zero MusicBrainz and cover requests; the runner never runs a network step without `online` |
| 3 | A run with a metadata file, offline, produces the same folder as the separate commands, byte for byte except timestamps | **Not demonstrated.** The tests use a fake rip; `auto` builds the same `RipArgs` the `rip` command would (checked in a test), but no full-disc `auto` run has been compared with the separate commands yet |
| 4 | Several candidates without `--pick` stop with exit code 2 and write nothing | Pass by test, with one difference from the wording: the raw MusicBrainz answer **is** kept, so `--pick` can be given without a second request. The album file, rip output and summary are not written |
| 5 | Re-running on a finished folder changes nothing | Pass by test for the pieces (saved answer, album file, cover and scan reused; existing rip output is a choice for the owner and nothing is replaced). Not demonstrated on a real finished folder |
| 6 | The disc state follows the rules for every combination | Pass: 10 table tests in `crates/workflow/tests/state.rs` |
| 7 | The summary validates and holds no contact string | Pass by test: summary and every file in `--out` checked for the contact text; validator rejects unknown fields, a forged state and contact-like hosts |
| 8 | Lint, format, whole workspace tests; hardware run recorded | Lint, format and tests pass (990 tests). **Hardware run of a whole disc with `--online`: not done**; it needs a disc in the drive and the owner's go-ahead for the two live requests |

## Differences from the spec as approved
- Offline database checks are the existing `--accuraterip-entry` and `--ctdb-response` options passed through to `rip`; `auto` does not look for a saved answer in the folder by itself.
- The sub-channel scan runs before `rip` makes its up-front output checks, so existing rip output is found after the scan, not before it.
- The disc state's top value is named `matches_database_entry` and is worded "Securely extracted; every track matches a database entry" (Open Question 1, as proposed).

## Not demonstrated, and known gaps
- A whole-disc `auto` run on hardware (offline or online), and its comparison with the separate commands.
- The conversion of a real `AllOutcome` into the summary's track list (`rip_summary`) is checked only by running it; no test builds a real rip log for it.
- A second drive, a scratched disc, multi-disc.
