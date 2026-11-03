//! One HTTPS GET of the published offset page, with limits.

use std::time::Duration;

use thiserror::Error;

/// The page the list is read from.
pub const SOURCE_URL: &str = "https://www.accuraterip.com/driveoffsets.htm";

/// Says what the request is, so the site's operator can see it is a person's own tool.
pub const USER_AGENT: &str = concat!(
    "flacripper-discovery/",
    env!("CARGO_PKG_VERSION"),
    " (personal tool; one request made at the user's explicit request)"
);

#[derive(Debug, Clone, Copy)]
pub struct FetchLimits {
    pub timeout: Duration,
    /// The largest page accepted. The real page is under 2 MB.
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
    #[error("the server answered with HTTP status {0}")]
    Status(u16),
    #[error("the page is larger than {0} bytes")]
    TooLarge(u64),
    #[error("could not fetch the offset page: {0}")]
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

/// Windows-1252 as the page is served: ASCII and Latin-1 as they are, plus the printable
/// characters in 0x80..0x9F.
fn decode_windows_1252(bytes: &[u8]) -> String {
    const HIGH: [char; 32] = [
        '€', '\u{FFFD}', '‚', 'ƒ', '„', '…', '†', '‡', 'ˆ', '‰', 'Š', '‹', 'Œ', '\u{FFFD}', 'Ž',
        '\u{FFFD}', '\u{FFFD}', '‘', '’', '“', '”', '•', '–', '—', '˜', '™', 'š', '›', 'œ',
        '\u{FFFD}', 'ž', 'Ÿ',
    ];
    bytes
        .iter()
        .map(|&b| match b {
            0x80..=0x9F => HIGH[usize::from(b - 0x80)],
            b => char::from(b),
        })
        .collect()
}

/// GET `url` (https only) and return the page text.
pub fn fetch_page(url: &str, limits: &FetchLimits) -> Result<String, FetchError> {
    let loopback = is_loopback_http(url);
    if !url.starts_with("https://") && !loopback {
        return Err(FetchError::NotHttps(url.to_string()));
    }
    let agent: ureq::Agent = ureq::Agent::config_builder()
        .timeout_global(Some(limits.timeout))
        .user_agent(USER_AGENT)
        .https_only(!loopback)
        .max_redirects(3)
        .build()
        .into();
    let mut response = agent.get(url).call().map_err(|e| match e {
        ureq::Error::StatusCode(code) => FetchError::Status(code),
        other => FetchError::Network(other.to_string()),
    })?;
    let bytes = response
        .body_mut()
        .with_config()
        .limit(limits.max_bytes)
        .read_to_vec()
        .map_err(|e| match e {
            ureq::Error::BodyExceedsLimit(_) => FetchError::TooLarge(limits.max_bytes),
            other => FetchError::Network(other.to_string()),
        })?;
    Ok(decode_windows_1252(&bytes))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_https_or_the_local_machine_is_accepted() {
        assert!(is_loopback_http("http://127.0.0.1:8080/x"));
        assert!(is_loopback_http("http://localhost/x"));
        assert!(!is_loopback_http("http://localhost.evil.example/x"));
        assert!(!is_loopback_http("http://example.com/x"));
        assert!(!is_loopback_http("ftp://127.0.0.1/x"));
    }

    #[test]
    fn windows_1252_decodes_ascii_latin1_and_the_extra_block() {
        assert_eq!(decode_windows_1252(b"abc"), "abc");
        assert_eq!(decode_windows_1252(&[0xE9]), "é");
        assert_eq!(decode_windows_1252(&[0x99, 0x80]), "™€");
    }
}
