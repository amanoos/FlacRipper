//! Turning discovery results into an honest, evidence-labelled report (JSON and Markdown).

mod c2;
mod cache;
mod edges;
mod markdown;
mod offset;
mod outcome;
mod overlap;
mod repeat;
mod report;
mod stream;
mod time;
mod validate;
mod validation;

pub use c2::{assess_c2, C2Assessment, C2ProbeRecord};
pub use cache::{
    assess_cache, choose_cache_regions, run_cache_test, CacheAssessment, CachePlan,
    CacheTestResult, CacheTrial, CacheTrialRecord, CacheVerdict,
};
pub use edges::{
    assess_lead_out, assess_pregap, EdgeReadRecord, LeadOutFinding, PregapFinding,
    EDGE_PROBE_SECTORS, PREGAP_PROBE_LBA,
};
pub use markdown::render_markdown;
pub use offset::{find_offset, find_offset_validated, OffsetEntry, OffsetFinding, OffsetSnapshot};
pub use outcome::{judge, RunVerdict};
pub use overlap::{
    choose_overlap_positions, run_overlap_test, OverlapComparison, OverlapPlan, OverlapPosition,
    OverlapTestResult,
};
pub use repeat::{run_repeat_read, RepeatReadResult};
pub use report::{
    to_json, Findings, NotTested, Report, ReportInput, SystemInfo, ToolInfo, SCHEMA_VERSION,
};
pub use stream::{assess_accurate_stream, AccurateStreamAssessment};
pub use time::{compact_utc, format_utc};
pub use validate::validate_report_json;
pub use validation::{OffsetValidation, ValidationMeasurement, ValidationSet};
