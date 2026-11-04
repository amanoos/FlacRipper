//! The one HTTPS request that asks the CUETools database (CTDB) about a disc.
//!
//! What it sends is the lookup URL and nothing else: the disc's table of contents is in the URL.
//! No cookies, no account, no e-mail address, no redirects. It runs only when the user asks.

use std::time::Duration;

use thiserror::Error;

/// Every lookup goes to this server and script; nothing else can be fetched with
/// [`fetch_lookup`].
pub const LOOKUP_PREFIX: &str = "https://db.cue.tools/lookup2.php?";

/// Says what the request is, so the server's operator can see it is a person's own tool.
pub const USER_AGENT: &str = concat!(
    "flacripper-discovery/",
    env!("CARGO_PKG_VERSION"),
    " (personal tool; one request per disc, made at the user's explicit request)"
);

#[derive(Debug, Clone, Copy)]
pub struct FetchLimits {
    pub timeout: Duration,
    /// The largest answer accepted. Real answers are a few kilobytes to a few hundred.
    pub max_bytes: u64,
}

impl Default for FetchLimits {
    fn default() -> Self {
        Self {
            timeout: Duration::from_secs(30),
            max_bytes: 8 * 1024 * 1024,
        }
    }
}

#[derive(Debug, Error)]
pub enum FetchError {
    #[error("refusing {0}: only https:// addresses are fetched")]
    NotHttps(String),
    #[error("refusing {0}: a CTDB lookup may only go to {LOOKUP_PREFIX}")]
    NotCtdb(String),
    #[error("the server answered with HTTP status {0}")]
    Status(u16),
    #[error("the answer is larger than {0} bytes")]
    TooLarge(u64),
    #[error("the answer is not text")]
    NotText,
    #[error("could not fetch the answer: {0}")]
    Network(String),
}

/// Plain http is allowed only to the machine itself, so tests can use a local server.
fn is_loopback_http(url: &str) -> bool {
    ["http://127.0.0.1", "http://localhost", "http://[::1]"]
        .iter()
        .any(|prefix| {
            url.strip_prefix(prefix)
                .is_some_and(|rest| rest.is_empty() || rest.starts_with([':', '/']))
        })
}

/// GET `url` (https, or http to this machine) and return the answer as text. Redirects are not
/// followed.
pub fn fetch_text(url: &str, limits: &FetchLimits) -> Result<String, FetchError> {
    let loopback = is_loopback_http(url);
    if !url.starts_with("https://") && !loopback {
        return Err(FetchError::NotHttps(url.to_string()));
    }
    let agent: ureq::Agent = ureq::Agent::config_builder()
        .timeout_global(Some(limits.timeout))
        .user_agent(USER_AGENT)
        .https_only(!loopback)
        .max_redirects(0)
        .build()
        .into();
    let mut response = agent.get(url).call().map_err(|e| match e {
        ureq::Error::StatusCode(code) => FetchError::Status(code),
        other => FetchError::Network(other.to_string()),
    })?;
    // Without redirects a 3xx comes back as a response; it is not an answer.
    let status = response.status().as_u16();
    if status != 200 {
        return Err(FetchError::Status(status));
    }
    let bytes = response
        .body_mut()
        .with_config()
        .limit(limits.max_bytes)
        .read_to_vec()
        .map_err(|e| match e {
            ureq::Error::BodyExceedsLimit(_) => FetchError::TooLarge(limits.max_bytes),
            other => FetchError::Network(other.to_string()),
        })?;
    String::from_utf8(bytes).map_err(|_| FetchError::NotText)
}

/// Ask the CTDB server one lookup. `url` must be a lookup URL for the CTDB server (the one
/// `ctdb::lookup_url` builds); any other address is refused before a connection is made.
pub fn fetch_lookup(url: &str, limits: &FetchLimits) -> Result<String, FetchError> {
    if !url.starts_with(LOOKUP_PREFIX) {
        return Err(FetchError::NotCtdb(url.to_string()));
    }
    fetch_text(url, limits)
}
