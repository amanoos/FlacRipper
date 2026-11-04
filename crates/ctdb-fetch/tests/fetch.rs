//! The CTDB lookup request against a throwaway local server: no internet is used.

use std::io::{Read, Write};
use std::net::TcpListener;
use std::thread;
use std::time::{Duration, Instant};

use ctdb_fetch::{fetch_lookup, fetch_text, FetchError, FetchLimits, LOOKUP_PREFIX};

/// Serve one canned response to the next connection; return the address and a handle that
/// yields the request text the client sent.
fn serve_once(response: Vec<u8>) -> (String, thread::JoinHandle<String>) {
    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    let url = format!(
        "http://{}/lookup2.php?version=3&ctdb=1&toc=0:100:200",
        listener.local_addr().unwrap()
    );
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

fn ok_response(body: &[u8]) -> Vec<u8> {
    let mut r = format!(
        "HTTP/1.1 200 OK\r\nContent-Type: text/xml; charset=UTF-8\r\nContent-Length: {}\r\nConnection: close\r\n\r\n",
        body.len()
    )
    .into_bytes();
    r.extend_from_slice(body);
    r
}

#[test]
fn an_answer_is_fetched_and_the_request_identifies_the_tool_and_sends_nothing_else() {
    let (url, request) = serve_once(ok_response(b"<ctdb></ctdb>"));
    let text = fetch_text(&url, &FetchLimits::default()).unwrap();
    assert_eq!(text, "<ctdb></ctdb>");

    let request = request.join().unwrap();
    assert!(
        request.starts_with("GET /lookup2.php?version=3&ctdb=1&toc=0:100:200 HTTP/1.1"),
        "{request}"
    );
    let lower = request.to_lowercase();
    assert!(
        lower.contains("user-agent: flacripper-discovery/"),
        "{request}"
    );
    assert!(!lower.contains("cookie"), "{request}");
    assert!(!lower.contains("authorization"), "{request}");
    assert!(
        !lower.contains('@'),
        "no e-mail address in the request: {request}"
    );
}

#[test]
fn an_error_status_is_reported_with_its_code() {
    let (url, _r) = serve_once(
        b"HTTP/1.1 503 Service Unavailable\r\nContent-Length: 0\r\nConnection: close\r\n\r\n"
            .to_vec(),
    );
    match fetch_text(&url, &FetchLimits::default()) {
        Err(FetchError::Status(503)) => {}
        other => panic!("expected Status(503), got {other:?}"),
    }
}

#[test]
fn a_redirect_is_not_followed() {
    let (url, _r) = serve_once(
        b"HTTP/1.1 302 Found\r\nLocation: https://elsewhere.example/x\r\nContent-Length: 0\r\nConnection: close\r\n\r\n"
            .to_vec(),
    );
    assert!(fetch_text(&url, &FetchLimits::default()).is_err());
}

#[test]
fn an_oversized_answer_is_refused() {
    let (url, _r) = serve_once(ok_response(&vec![b'x'; 5_000]));
    let limits = FetchLimits {
        timeout: Duration::from_secs(5),
        max_bytes: 1_000,
    };
    match fetch_text(&url, &limits) {
        Err(FetchError::TooLarge(1_000)) => {}
        other => panic!("expected TooLarge, got {other:?}"),
    }
}

#[test]
fn an_answer_that_is_not_text_is_refused() {
    let (url, _r) = serve_once(ok_response(&[0xff, 0xfe, 0xfd]));
    assert!(matches!(
        fetch_text(&url, &FetchLimits::default()),
        Err(FetchError::NotText)
    ));
}

#[test]
fn a_server_that_never_answers_times_out() {
    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    let url = format!(
        "http://{}/lookup2.php?toc=0:1",
        listener.local_addr().unwrap()
    );
    let _hold = thread::spawn(move || {
        let (_stream, _) = listener.accept().unwrap();
        thread::sleep(Duration::from_secs(3));
    });
    let limits = FetchLimits {
        timeout: Duration::from_millis(400),
        max_bytes: 1_000,
    };
    let started = Instant::now();
    assert!(matches!(
        fetch_text(&url, &limits),
        Err(FetchError::Network(_))
    ));
    assert!(started.elapsed() < Duration::from_secs(2));
}

#[test]
fn plain_http_to_another_machine_is_refused_without_a_connection() {
    for url in [
        "http://db.cue.tools/lookup2.php?toc=0:1",
        "http://example.com/x",
        "ftp://127.0.0.1/x",
        "http://localhost.evil.example/x",
    ] {
        assert!(
            matches!(
                fetch_text(url, &FetchLimits::default()),
                Err(FetchError::NotHttps(_))
            ),
            "{url}"
        );
    }
}

#[test]
fn a_lookup_may_only_go_to_the_ctdb_server() {
    assert_eq!(LOOKUP_PREFIX, "https://db.cue.tools/lookup2.php?");
    for url in [
        "https://example.com/lookup2.php?toc=0:1",
        "https://db.cue.tools.evil.example/lookup2.php?toc=0:1",
        "https://db.cue.tools/other.php?toc=0:1",
        "http://db.cue.tools/lookup2.php?toc=0:1",
        "http://127.0.0.1:9/lookup2.php?toc=0:1",
    ] {
        assert!(
            matches!(
                fetch_lookup(url, &FetchLimits::default()),
                Err(FetchError::NotCtdb(_))
            ),
            "{url}"
        );
    }
}
