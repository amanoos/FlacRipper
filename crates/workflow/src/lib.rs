//! One command for a whole disc: the rules that turn the per-track results into one plain state
//! for the disc, and the disc summary that records what the run did.
//!
//! Nothing here reads a drive or touches the network. The steps themselves live in the caller;
//! this crate decides the order, what is skipped, when to stop, and what the outcome is called.

mod run;
mod state;
mod summary;

pub use run::{run_steps, run_steps_observed, End, RunReport, Step, StepOutcome};
pub use state::{disc_state, DiscState, RunInput, TrackInput};
pub use summary::{
    parse_summary, DiscSummary, RequestEntry, StepEntry, SummaryError, SummaryInput, ToolEntry,
    TrackEntry, SUMMARY_SCHEMA_VERSION,
};
