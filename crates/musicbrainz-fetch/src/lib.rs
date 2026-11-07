//! The one HTTPS request that asks MusicBrainz about a disc ID.
//!
//! MusicBrainz asks every client to identify itself with a contact. The contact is given at run
//! time and goes into the `User-Agent` header of that one request; it is not stored anywhere by
//! this crate. No cookies, no account, no redirects. It runs only when the user asks.

use std::time::Duration;

use thiserror::Error;

/// Every lookup goes to this service; nothing else can be fetched with [`fetch_lookup`].
pub const LOOKUP_PREFIX: &str = "https://musicbrainz.org/ws/2/discid/";

const MAX_CONTACT_CHARS: usize = 200;

/// Who MusicBrainz may write to about this client: a name with a web address, or an e-mail
/// address. One clean line, so it cannot add headers.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Contact(String);

#[derive(Debug, Clone, Copy, PartialEq, Eq, Error)]
pub enum ContactError {
    #[error("the contact is empty")]
    Empty,
    #[error("the contact may not contain control characters or line breaks")]
    Control,
    #[error("the contact is longer than {MAX_CONTACT_CHARS} characters")]
    TooLong,
    #[error("the contact needs a web address (http:// or https://) or an e-mail address")]
    NoWayToReach,
}

/// The contact used when nobody gives another: the project's public page. MusicBrainz asks for
/// a way to reach the application's maintainers, not each person who runs it, and needs no
/// registration or key. It is a web address only; no name and no e-mail address.
pub const PROJECT_CONTACT: &str = "https://github.com/amanoos/FlacRipper";

impl Contact {
    /// The built-in contact ([`PROJECT_CONTACT`]).
    pub fn project() -> Self {
        Self(PROJECT_CONTACT.to_string())
    }

    pub fn new(text: &str) -> Result<Self, ContactError> {
        let text = text.trim();
        if text.is_empty() {
            return Err(ContactError::Empty);
        }
        if text.chars().any(char::is_control) {
            return Err(ContactError::Control);
        }
        if text.chars().count() > MAX_CONTACT_CHARS {
            return Err(ContactError::TooLong);
        }
        if !(text.contains("http://") || text.contains("https://") || text.contains('@')) {
            return Err(ContactError::NoWayToReach);
        }
        Ok(Self(text.to_string()))
    }

    pub fn as_str(&self) -> &str {
        &self.0
    }

    /// `flacripper-discovery/<version> ( <contact> )`, the form MusicBrainz documents.
    pub fn user_agent(&self) -> String {
        format!(
            "flacripper-discovery/{} ( {} )",
            env!("CARGO_PKG_VERSION"),
            self.0
        )
    }
}

#[derive(Debug, Clone, Copy)]
pub struct FetchLimits {
    pub timeout: Duration,
    /// The largest answer accepted. A disc with many releases is a few hundred kilobytes.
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
    #[error("refusing {0}: a MusicBrainz lookup may only go to {LOOKUP_PREFIX}")]
    NotMusicBrainz(String),
    #[error(
        "the server answered with HTTP status {status}{}",
        message_suffix(message)
    )]
    Status { status: u16, message: String },
    #[error("the answer is larger than {0} bytes")]
    TooLarge(u64),
    #[error("the answer is not text")]
    NotText,
    #[error("could not fetch the answer: {0}")]
    Network(String),
}

fn message_suffix(message: &str) -> String {
    if message.is_empty() {
        String::new()
    } else {
        format!(": {message}")
    }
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
pub fn fetch_text(
    url: &str,
    contact: &Contact,
    limits: &FetchLimits,
) -> Result<String, FetchError> {
    let loopback = is_loopback_http(url);
    if !url.starts_with("https://") && !loopback {
        return Err(FetchError::NotHttps(url.to_string()));
    }
    let agent: ureq::Agent = ureq::Agent::config_builder()
        .timeout_global(Some(limits.timeout))
        .user_agent(contact.user_agent())
        .http_status_as_error(false)
        .https_only(!loopback)
        .max_redirects(0)
        .build()
        .into();
    let mut response = agent
        .get(url)
        .header("Accept", "application/json")
        .call()
        .map_err(|e| FetchError::Network(e.to_string()))?;
    // Without redirects a 3xx comes back as a response; it is not an answer.
    let status = response.status().as_u16();
    if status != 200 {
        // The server's own explanation (MusicBrainz sends a short JSON error), kept short.
        let message = response
            .body_mut()
            .with_config()
            .limit(2000)
            .read_to_string()
            .unwrap_or_default();
        return Err(FetchError::Status {
            status,
            message: message.trim().to_string(),
        });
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

/// Ask MusicBrainz one disc-ID lookup. `url` must start with [`LOOKUP_PREFIX`]; any other address
/// is refused before a connection is made.
pub fn fetch_lookup(
    url: &str,
    contact: &Contact,
    limits: &FetchLimits,
) -> Result<String, FetchError> {
    if !url.starts_with(LOOKUP_PREFIX) {
        return Err(FetchError::NotMusicBrainz(url.to_string()));
    }
    fetch_text(url, contact, limits)
}

/// A search by album name and the lookup of one release go to this service.
pub const RELEASE_PREFIX: &str = "https://musicbrainz.org/ws/2/release/";

/// Ask MusicBrainz one release search or one release lookup. `url` must start with
/// [`RELEASE_PREFIX`]; any other address is refused before a connection is made.
pub fn fetch_release(
    url: &str,
    contact: &Contact,
    limits: &FetchLimits,
) -> Result<String, FetchError> {
    if !url.starts_with(RELEASE_PREFIX) {
        return Err(FetchError::NotMusicBrainz(url.to_string()));
    }
    fetch_text(url, contact, limits)
}
