//! The request that fetches a release's front cover from the Cover Art Archive.
//!
//! The Archive answers with redirects to files on archive.org, so this crate follows them, by
//! hand and under `cover-art`'s rules: at most three, https only, only coverartarchive.org and
//! archive.org hosts, no loops. Each request names the tool and the contact like the MusicBrainz
//! one does. It runs only when the user asks.

use std::time::Duration;

use cover_art::{check_redirect, RedirectError, MAX_DOWNLOAD_BYTES};
use musicbrainz_fetch::Contact;
use thiserror::Error;

#[derive(Debug, Clone, Copy)]
pub struct Limits {
    pub timeout: Duration,
    /// The largest picture accepted from the server.
    pub max_bytes: u64,
}

impl Default for Limits {
    fn default() -> Self {
        Self {
            timeout: Duration::from_secs(30),
            max_bytes: MAX_DOWNLOAD_BYTES,
        }
    }
}

#[derive(Debug, Error)]
pub enum CoverError {
    #[error(transparent)]
    Redirect(#[from] RedirectError),
    #[error("the redirects lead back to {0}")]
    Loop(String),
    #[error("the server answered {0} (redirect) without saying where to")]
    NoLocation(u16),
    #[error("the server answered with HTTP status {0}")]
    Status(u16),
    #[error("refusing {0}: only https:// addresses are fetched")]
    NotHttps(String),
    #[error("the picture is larger than {0} bytes")]
    TooLarge(u64),
    #[error("could not fetch the picture: {0}")]
    Network(String),
}

/// One answer, redirects not followed.
#[derive(Debug, Clone)]
pub struct Response {
    pub status: u16,
    pub location: Option<String>,
    /// Only filled for status 200.
    pub body: Vec<u8>,
}

#[derive(Debug)]
pub enum Outcome {
    Image {
        bytes: Vec<u8>,
        final_url: String,
        hops: usize,
    },
    /// The release has no front cover (HTTP 404, at any step).
    NoCover,
}

/// Follow the chain from `start`, asking each address with `step`. An address that
/// `cover_art::check_redirect` refuses is never asked.
pub fn follow(
    start: &str,
    step: &mut dyn FnMut(&str) -> Result<Response, CoverError>,
) -> Result<Outcome, CoverError> {
    let mut url = check_redirect(start, 0)?;
    let mut seen = vec![url.clone()];
    let mut hops = 0;
    loop {
        let response = step(&url)?;
        match response.status {
            200 => {
                return Ok(Outcome::Image {
                    bytes: response.body,
                    final_url: url,
                    hops,
                })
            }
            404 => return Ok(Outcome::NoCover),
            301 | 302 | 303 | 307 | 308 => {
                let location = response
                    .location
                    .ok_or(CoverError::NoLocation(response.status))?;
                hops += 1;
                let next = check_redirect(&location, hops)?;
                if seen.contains(&next) {
                    return Err(CoverError::Loop(next));
                }
                seen.push(next.clone());
                url = next;
            }
            other => return Err(CoverError::Status(other)),
        }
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

/// One GET, no redirects followed. The body is read only for a 200.
pub fn get_once(url: &str, contact: &Contact, limits: &Limits) -> Result<Response, CoverError> {
    let loopback = is_loopback_http(url);
    if !url.starts_with("https://") && !loopback {
        return Err(CoverError::NotHttps(url.to_string()));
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
        .call()
        .map_err(|e| CoverError::Network(e.to_string()))?;
    let status = response.status().as_u16();
    let location = response
        .headers()
        .get("location")
        .and_then(|v| v.to_str().ok())
        .map(str::to_string);
    let body = if status == 200 {
        response
            .body_mut()
            .with_config()
            .limit(limits.max_bytes)
            .read_to_vec()
            .map_err(|e| match e {
                ureq::Error::BodyExceedsLimit(_) => CoverError::TooLarge(limits.max_bytes),
                other => CoverError::Network(other.to_string()),
            })?
    } else {
        Vec::new()
    };
    Ok(Response {
        status,
        location,
        body,
    })
}

/// Fetch the front cover at `url` (an address from `cover_art::front_url`), following the
/// Archive's redirects under the rules above.
pub fn fetch_front(url: &str, contact: &Contact, limits: &Limits) -> Result<Outcome, CoverError> {
    follow(url, &mut |next| get_once(next, contact, limits))
}
