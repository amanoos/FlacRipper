//! Following the Cover Art Archive's redirects: the rules (with a stand-in for the network) and
//! the single request (against a throwaway local server). No internet is used.

use std::io::{Read, Write};
use std::net::TcpListener;
use std::thread;
use std::time::Duration;

use cover_art::RedirectError;
use cover_art_fetch::{follow, get_once, CoverError, Limits, Outcome, Response};
use musicbrainz_fetch::Contact;

const START: &str =
    "https://coverartarchive.org/release/ad96923b-54ba-353a-9c22-7703743dbfaf/front-500";

fn redirect(to: &str) -> Response {
    Response {
        status: 307,
        location: Some(to.to_string()),
        body: Vec::new(),
    }
}

fn ok(body: &[u8]) -> Response {
    Response {
        status: 200,
        location: None,
        body: body.to_vec(),
    }
}

/// A network that answers from a table and records every address asked.
fn run(start: &str, table: &[(&str, Response)]) -> (Result<Outcome, CoverError>, Vec<String>) {
    let mut asked = Vec::new();
    let result = follow(start, &mut |url| {
        asked.push(url.to_string());
        table
            .iter()
            .find(|(u, _)| *u == url)
            .map(|(_, r)| r.clone())
            .ok_or_else(|| CoverError::Network(format!("unexpected request to {url}")))
    });
    (result, asked)
}

#[test]
fn the_real_chain_ends_in_the_image() {
    let a = "https://s3.us.archive.org/download/x/x-1.jpg";
    let b = "https://ia800000.us.archive.org/1/items/x/x-1_thumb500.jpg";
    let (result, asked) = run(
        START,
        &[(START, redirect(a)), (a, redirect(b)), (b, ok(b"IMAGE"))],
    );
    match result.unwrap() {
        Outcome::Image {
            bytes,
            final_url,
            hops,
        } => {
            assert_eq!(bytes, b"IMAGE");
            assert_eq!(final_url, b);
            assert_eq!(hops, 2);
        }
        other => panic!("{other:?}"),
    }
    assert_eq!(asked, [START, a, b]);
}

#[test]
fn no_cover_is_a_normal_outcome_at_any_step() {
    let not_found = Response {
        status: 404,
        location: None,
        body: Vec::new(),
    };
    let (result, _) = run(START, &[(START, not_found.clone())]);
    assert!(matches!(result, Ok(Outcome::NoCover)));
    let a = "https://archive.org/download/x/x-1_thumb500.jpg";
    let (result, _) = run(START, &[(START, redirect(a)), (a, not_found)]);
    assert!(matches!(result, Ok(Outcome::NoCover)));
}

#[test]
fn a_redirect_to_another_host_is_never_requested() {
    let evil = "https://evil.example/x.jpg";
    let (result, asked) = run(START, &[(START, redirect(evil)), (evil, ok(b"X"))]);
    assert!(matches!(
        result,
        Err(CoverError::Redirect(RedirectError::Refused(_)))
    ));
    assert_eq!(asked, [START]);
}

#[test]
fn a_start_address_off_the_allowed_hosts_is_refused_before_any_request() {
    let (result, asked) = run("https://example.com/front", &[]);
    assert!(matches!(
        result,
        Err(CoverError::Redirect(RedirectError::Refused(_)))
    ));
    assert!(asked.is_empty());
}

#[test]
fn a_loop_is_stopped() {
    let a = "https://archive.org/a";
    let b = "https://archive.org/b";
    let (result, asked) = run(
        START,
        &[(START, redirect(a)), (a, redirect(b)), (b, redirect(a))],
    );
    assert!(matches!(result, Err(CoverError::Loop(_))), "{result:?}");
    assert!(asked.len() <= 4);
}

#[test]
fn a_fourth_redirect_is_not_followed() {
    let h1 = "https://archive.org/1";
    let h2 = "https://archive.org/2";
    let h3 = "https://archive.org/3";
    let h4 = "https://archive.org/4";
    let (result, asked) = run(
        START,
        &[
            (START, redirect(h1)),
            (h1, redirect(h2)),
            (h2, redirect(h3)),
            (h3, redirect(h4)),
            (h4, ok(b"X")),
        ],
    );
    assert!(matches!(
        result,
        Err(CoverError::Redirect(RedirectError::TooMany))
    ));
    assert!(!asked.contains(&h4.to_string()));
}

#[test]
fn a_redirect_without_a_location_and_other_statuses_are_errors() {
    let no_location = Response {
        status: 307,
        location: None,
        body: Vec::new(),
    };
    let (result, _) = run(START, &[(START, no_location)]);
    assert!(matches!(result, Err(CoverError::NoLocation(307))));
    let busy = Response {
        status: 503,
        location: None,
        body: Vec::new(),
    };
    let (result, _) = run(START, &[(START, busy)]);
    assert!(matches!(result, Err(CoverError::Status(503))));
}

// ---- the single request, against a local server ----

fn serve_once(response: Vec<u8>) -> (String, thread::JoinHandle<String>) {
    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    let url = format!("http://{}/front-500", listener.local_addr().unwrap());
    let handle = thread::spawn(move || {
        let (mut stream, _) = listener.accept().unwrap();
        let mut request = Vec::new();
        let mut buf = [0u8; 512];
        while !request.windows(4).any(|w| w == b"\r\n\r\n") {
            let n = stream.read(&mut buf).unwrap_or(0);
            if n == 0 {
                break;
            }
            request.extend_from_slice(&buf[..n]);
        }
        let _ = stream.write_all(&response);
        let _ = stream.flush();
        String::from_utf8_lossy(&request).into_owned()
    });
    (url, handle)
}

fn contact() -> Contact {
    Contact::new("Test User, https://example.org/test").unwrap()
}

#[test]
fn one_request_returns_the_redirect_without_following_it_and_names_the_tool() {
    let (url, request) = serve_once(
        b"HTTP/1.1 307 Temporary Redirect\r\nLocation: https://s3.us.archive.org/x.jpg\r\nContent-Length: 0\r\nConnection: close\r\n\r\n"
            .to_vec(),
    );
    let response = get_once(&url, &contact(), &Limits::default()).unwrap();
    assert_eq!(response.status, 307);
    assert_eq!(
        response.location.as_deref(),
        Some("https://s3.us.archive.org/x.jpg")
    );
    let request = request.join().unwrap().to_lowercase();
    assert!(
        request.contains("user-agent: flacripper-discovery/"),
        "{request}"
    );
    assert!(request.contains("( test user, https://example.org/test )"));
    assert!(!request.contains("cookie"));
}

#[test]
fn one_request_returns_the_body_of_a_200_within_the_limit() {
    let body = b"\xFF\xD8\xFFpicture";
    let mut response = format!(
        "HTTP/1.1 200 OK\r\nContent-Type: image/jpeg\r\nContent-Length: {}\r\nConnection: close\r\n\r\n",
        body.len()
    )
    .into_bytes();
    response.extend_from_slice(body);
    let (url, _r) = serve_once(response);
    let got = get_once(&url, &contact(), &Limits::default()).unwrap();
    assert_eq!(got.status, 200);
    assert_eq!(got.body, body);
}

#[test]
fn an_oversized_body_is_refused() {
    let mut response =
        b"HTTP/1.1 200 OK\r\nContent-Length: 5000\r\nConnection: close\r\n\r\n".to_vec();
    response.extend_from_slice(&[b'x'; 5000]);
    let (url, _r) = serve_once(response);
    let limits = Limits {
        timeout: Duration::from_secs(5),
        max_bytes: 1000,
    };
    assert!(matches!(
        get_once(&url, &contact(), &limits),
        Err(CoverError::TooLarge(1000))
    ));
}

#[test]
fn plain_http_to_another_machine_is_refused_without_a_connection() {
    for url in ["http://coverartarchive.org/x", "http://example.com/x"] {
        assert!(
            matches!(
                get_once(url, &contact(), &Limits::default()),
                Err(CoverError::NotHttps(_))
            ),
            "{url}"
        );
    }
}
