# Spec: `discovery-app`

**Depends on:** drive-characterization · **PRD:** Part I §8, §9, Milestone 1

## Objective
A small standalone CLI (`discovery.exe`) that runs the discovery and characterization workflow and writes reports. CLI-first by decision; the PRD's four screens (Overview / Capability Tests / Extraction Test / Results) map to subcommands and are rebuilt in the GUI later. No ripping logic lives here.

## Commands
| Command | Behavior |
|---|---|
| `probe [--drive X:]` | List drives; show identity (INQUIRY) and Windows driver info separately, transport, media state, advertised features |
| `tests [--drive X:] [--all-safe \| --only id,id]` | Run capability tests with progress; Ctrl-C cancels cleanly |
| `read-test --drive X: --track N [--repeat K] [--range lba-lba]` | Read to PCM, repeat reads, compare, print checksums |
| `report --drive X: [--out DIR] [--media "label"]` | Run all safe tests and write `report.json` + `report.md` |
| `--offline` (default) / `--online-lookups` | Network lookups off unless requested |

Exit codes: `0` ok · `1` completed with findings/failed tests · `2` usage error · `3` no drive/disc/unreadable · `130` cancelled. A partial report is always written when tests started.

## Testing
- Unit: argument parsing, exit-code mapping, output formatting golden tests.
- Integration with fake transport (injected via test-only constructor): no drive, no disc, unsupported command, cancel mid-test → expected message, exit code, partial report on disk.
- Hardware (gated): end-to-end `report` on DUD1N + clean CD; JSON validates against schema.

## Boundaries
- Always: print the media label prompt; show evidence state and source next to every result.
- Ask first: adding interactive prompts; changing report default location.
- Never: write outside the chosen output dir; send data over the network without `--online-lookups`.

## Success Criteria
All ten acceptance criteria of SPEC.md demonstrably met on the reference workstation; Milestone 1 exit gate: a complete, honest DUD1N capability report including unknowns.
