//! Optional online refresh of the drive-offset list.
//!
//! This is the only crate in the project that uses the network, and it is used only when the
//! person running the tool asks for it (`report --online-lookups`). It fetches one public page,
//! turns it into an [`OffsetSnapshot`](drive_characterization::OffsetSnapshot), and does nothing
//! else: no background requests, no uploads, no cookies.
//!
//! The page carries a copyright notice and states no licence. The tool therefore never ships the
//! fetched list: it is saved only on the machine that fetched it, for that person's own use.

mod fetch;
mod parse;

pub use fetch::{fetch_page, FetchError, FetchLimits, SOURCE_URL, USER_AGENT};
pub use parse::{parse_offsets_page, MIN_REAL_ROWS};

use drive_characterization::OffsetSnapshot;

/// Fetch the published list and parse it, stamping the snapshot with `snapshot_date`.
/// `min_rows` is the least number of table rows a complete page holds ([`MIN_REAL_ROWS`] for the
/// real one).
pub fn fetch_snapshot(
    url: &str,
    limits: &FetchLimits,
    snapshot_date: &str,
    min_rows: usize,
) -> Result<OffsetSnapshot, String> {
    let page = fetch_page(url, limits).map_err(|e| e.to_string())?;
    parse_offsets_page(&page, snapshot_date, min_rows)
}
