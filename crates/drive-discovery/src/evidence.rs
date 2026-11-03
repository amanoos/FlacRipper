use serde::Serialize;

/// How much weight a reported fact deserves. These states are never interchangeable.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum Evidence {
    /// Demonstrated by a test run against the physical drive.
    Confirmed,
    /// Reported by the device or by Windows about itself; not independently tested.
    Advertised,
    /// Taken from a third-party reference such as an offset database.
    Database,
    /// A test showed the capability is absent or unreliable.
    Disproven,
    /// Could not be determined.
    Unknown,
    /// Deliberately not tested.
    NotTested,
}

/// A value together with its evidence state and where it came from.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct Evidenced<T> {
    pub value: T,
    pub evidence: Evidence,
    pub source: String,
}

impl<T> Evidenced<T> {
    pub fn new(value: T, evidence: Evidence, source: impl Into<String>) -> Self {
        Self {
            value,
            evidence,
            source: source.into(),
        }
    }
}

impl Evidence {
    /// The lowercase name used in JSON and reports.
    pub fn as_str(&self) -> &'static str {
        match self {
            Evidence::Confirmed => "confirmed",
            Evidence::Advertised => "advertised",
            Evidence::Database => "database",
            Evidence::Disproven => "disproven",
            Evidence::Unknown => "unknown",
            Evidence::NotTested => "not_tested",
        }
    }
}
