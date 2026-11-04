# Read-offset convention

This is the single definition of "read offset" used by every crate. External sources are translated at one place (`SampleOffset::from_database` in `crates/cd-extraction/src/offset.rs`); nothing else changes a sign.

## Units
| Term | Meaning |
|---|---|
| **frame** (also called a "sample" by AccurateRip) | One stereo pair: 16-bit left + 16-bit right = 4 bytes |
| **sector** | 588 frames = 2352 bytes of CDDA user data |
| **LBA** | Sector address; LBA 0 is the start of track 1. Negative LBAs are the lead-in |
| **MSF** | Minutes:seconds:frames as printed on a disc; `MSF = LBA + 150` sectors (2 seconds) |

Frame positions are counted from the first frame of LBA 0. Raw positions can be negative (lead-in).

## The convention
A drive with read offset **`o`** (in frames) returns its audio **`o` frames late**:

```
raw[r] == true[r - o]          true frame j is found at raw position j + o
```

- **Positive offset** (for example `+6`): the drive's output is shifted toward the end of the disc. To get the *last* `o` frames of the disc you must read past the readable area into the **lead-out**.
- **Negative offset**: the drive's output is shifted toward the start. To get the *first* `|o|` frames of the disc you must read before LBA 0 into the **lead-in**.
- **Zero**: raw and true positions coincide.

To read `n` true frames starting at true position `s`, read raw positions `[s + o, s + o + n)`, covering whole sectors, then keep the frames from `skip = (s + o) mod 588` onward (`plan_read` / `ReadPlan::window`).

### Example: `+6`
| Request | Raw range | Result |
|---|---|---|
| true frames `0..588` | `6..594` | read LBA 0 and 1, drop the first 6 frames |
| last 100 true frames of the disc | extends 6 frames past the end | **Unavailable** (6 frames after) unless lead-out is readable |

## Unavailable means unavailable
If any part of the raw range lies outside the readable area, `plan_read` returns `Unavailable { frames_before, frames_after }` and no data. Frames are **never** zero-filled, interpolated or repeated to cover the gap. Callers decide whether to try lead-in/lead-out overread (if the drive supports it, characterized later) or to report the affected frames.

The readable area passed to `plan_read` is raw frame positions, usually `0 .. leadout_lba * 588`.

## External databases
| Source | Convention | Translation |
|---|---|---|
| AccurateRip drive offsets | Published as a **"Correction Offset"**: the number you enter as EAC's "read sample offset correction". Positive makes the drive read *later*, so the last frames need the lead-out | numerically identical to the internal offset (`DatabaseConvention::AccurateRip`) |
| A source with the opposite sign | — | negated (`DatabaseConvention::Negated`); added only when a real source needs it |

## Validation status (important)
- The windowing logic is tested exhaustively against a **simulated** drive that obeys the convention above, for offsets −2000…+2000, sector boundaries and track boundaries.
- That proves the code is self-consistent. It does **not** prove that the convention matches how AccurateRip publishes its numbers, nor what the physical DUD1N does.
- The sign must be validated end to end on the real drive with a disc that has an AccurateRip match (Deliverable B, verification module). Until then the DUD1N's `+6` is a database value, `validated_for_physical_drive: false`.
- If that validation shows the opposite sign, only `DatabaseConvention::AccurateRip` changes; call sites do not.
- **Update (2026-11-03): validated on the DUD1N by the owner's decision.** A middle track of each of two discs, ripped securely at `--offset 6`, has the same CRC32 as the independent rips in the CUETools database (confidence 32 and 766), while the same tracks at offset 0 do not. The sign and the value are therefore right for this drive. The evidence and its limits are in `docs/offset-validation.md`. The tool reads that record: logs (schema 1.4) and reports show the offset as validated for that drive model and firmware revision only.

## Where the published numbers come from
- The list is [AccurateRip's drive offsets page](https://www.accuraterip.com/driveoffsets.htm). Its column is headed "Correction Offset"; the page itself does not define the sign. The meaning used here follows common EAC/AccurateRip usage (a positive correction reads later and needs the lead-out; see [Exact Audio Copy's offset notes](https://exactaudiocopy.de/offset-questions/)). That is a reading of community documentation, not something the page promises, which is one more reason the value is marked unvalidated until it is measured on the drive.
- **What the tool ships:** only the single entry for the reference drive (`hp HLDS - DVDROM DUD1N`, +6, 6 submissions, 100% agree, page read on 2026-11-02), which also appears in the PRD. The page states no license or terms of use and offers no download or API, so the full list is **not** bundled.
- **Using a full list:** `discovery report --offsets-file <path>` loads a list you supply (format version 1, see `crates/drive-characterization/data/offsets-seed.json`). Entries are `vendor - product` exactly as AccurateRip names drives; lookup ignores case and spacing only.
- **Decision (owner, 2026-11-03): fetch on demand, never ship.** `report --online-lookups` makes one HTTPS request to the page when, and only when, the person running the tool asks. The page carries a copyright notice ("All Rights Reserved", footer, checked 2026-11-03) and states no licence or terms, so the tool never bundles the fetched list: it is saved next to the reports (`accuraterip-offsets-<timestamp>.json`, in the git-ignored `reports/` folder by default) for that person's own reuse with `--offsets-file`. The request names the tool in its User-Agent, follows at most three redirects, is limited to 30 seconds and 8 MiB, and sends no cookies. Without the flag the tool makes no network request at all.
- **What the fetched list is, and is not:** a dated `Database` snapshot. A drive listed as `[Purged]` (found not to have a constant offset; 7 on 2026-11-03) and a drive listed twice with different offsets (9 on 2026-11-03) both give an *unknown* offset with the reason, never a guess. A drive listed twice with the same offset is merged (submissions added, lowest agreement kept). Rows without a "vendor - product" name or with unreadable numbers are left out. A page whose header has changed, or that holds fewer than 1 000 rows, is rejected rather than half-used. If the fetch fails the tool warns and falls back to the built-in single entry.
