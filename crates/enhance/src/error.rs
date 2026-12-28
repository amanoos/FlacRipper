use std::io;

use flac_output::FlacError;

/// Why an export did not happen. No variant leaves a finished folder behind.
#[derive(Debug, thiserror::Error)]
pub enum EnhanceError {
    /// Something about the request or the source folder; found before anything was written.
    #[error("{0}")]
    Refused(String),
    #[error("the export was cancelled; nothing was kept")]
    Cancelled,
    #[error("{file}: {stage} failed: {source}")]
    Track {
        file: String,
        stage: &'static str,
        #[source]
        source: FlacError,
    },
    #[error("{0} changed while it was being exported; nothing was kept")]
    SourceChanged(String),
    #[error("{context}: {source}")]
    Io {
        context: String,
        #[source]
        source: io::Error,
    },
}

impl EnhanceError {
    pub(crate) fn io(context: impl Into<String>, source: io::Error) -> Self {
        EnhanceError::Io {
            context: context.into(),
            source,
        }
    }
}

pub(crate) fn refused<T>(why: impl Into<String>) -> Result<T, EnhanceError> {
    Err(EnhanceError::Refused(why.into()))
}
