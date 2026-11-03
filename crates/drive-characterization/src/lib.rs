//! Turning discovery results into an honest, evidence-labelled report (JSON and Markdown).

mod markdown;
mod report;
mod time;
mod validate;

pub use markdown::render_markdown;
pub use report::{to_json, NotTested, Report, ReportInput, SystemInfo, ToolInfo, SCHEMA_VERSION};
pub use time::{compact_utc, format_utc};
pub use validate::validate_report_json;
