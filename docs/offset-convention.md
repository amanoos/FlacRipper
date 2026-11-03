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
| AccurateRip drive offsets | Positive = audio appears late | identical to internal (`DatabaseConvention::AccurateRip`) |
| A source with the opposite sign | — | negated (`DatabaseConvention::Negated`); added only when a real source needs it |

## Validation status (important)
- The windowing logic is tested exhaustively against a **simulated** drive that obeys the convention above, for offsets −2000…+2000, sector boundaries and track boundaries.
- That proves the code is self-consistent. It does **not** prove that the convention matches how AccurateRip publishes its numbers, nor what the physical DUD1N does.
- The sign must be validated end to end on the real drive with a disc that has an AccurateRip match (Deliverable B, verification module). Until then the DUD1N's `+6` is a database value, `validated_for_physical_drive: false`.
- If that validation shows the opposite sign, only `DatabaseConvention::AccurateRip` changes; call sites do not.
