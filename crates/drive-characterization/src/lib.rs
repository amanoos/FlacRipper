//! Turning discovery results into an honest, evidence-labelled report (JSON and Markdown).

mod cache;
mod markdown;
mod offset;
mod repeat;
mod report;
mod time;
mod validate;

pub use cache::{
    assess_cache, choose_cache_regions, run_cache_test, CacheAssessment, CachePlan,
    CacheTestResult, CacheTrial, CacheTrialRecord, CacheVerdict,
};
pub use markdown::render_markdown;
pub use offset::{find_offset, OffsetEntry, OffsetFinding, OffsetSnapshot};
pub use repeat::{run_repeat_read, RepeatReadResult};
pub use report::{
    to_json, Findings, NotTested, Report, ReportInput, SystemInfo, ToolInfo, SCHEMA_VERSION,
};
pub use time::{compact_utc, format_utc};
pub use validate::validate_report_json;
