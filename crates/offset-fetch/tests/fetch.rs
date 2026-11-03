//! fetch_page against a throwaway local server: no internet is used.

use std::io::{Read, Write};
use std::net::TcpListener;
use std::thread;
use std::time::Duration;

use offset_fetch::{fetch_page, FetchError, FetchLimits};

/// Serve one canned response to the next connection and return the address, plus a handle that
/// yields the request text the client sent.
fn serve_once(response: Vec<u8>) -> (String, thread::JoinHandle<String>) {
    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    let url = format!("http://{}/page.htm", listener.local_addr().unwrap());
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
        "HTTP/1.1 200 OK\r\nContent-Type: text/html\r\nContent-Length: {}\r\nConnection: close\r\n\r\n",
        body.len()
    )
    .into_bytes();
    r.extend_from_slice(body);
    r
}

#[test]
fn a_page_is_fetched_decoded_and_the_request_identifies_the_tool() {
    let (url, request) = serve_once(ok_response(b"caf\xE9 \x99 done"));
    let text = fetch_page(&url, &FetchLimits::default()).unwrap();
    assert_eq!(text, "café ™ done");

    let request = request.join().unwrap();
    assert!(request.starts_with("GET /page.htm HTTP/1.1"), "{request}");
    let lower = request.to_lowercase();
    assert!(
        lower.contains("user-agent: flacripper-discovery/"),
        "{request}"
    );
    assert!(!lower.contains("cookie"), "{request}");
}

#[test]
fn an_error_status_is_reported_with_its_code() {
    let (url, _h) = serve_once(
        b"HTTP/1.1 404 Not Found\r\nContent-Length: 0\r\nConnection: close\r\n\r\n".to_vec(),
    );
    let err = fetch_page(&url, &FetchLimits::default()).unwrap_err();
    assert!(matches!(err, FetchError::Status(404)), "{err}");
}

#[test]
fn a_page_larger_than_the_limit_is_refused() {
    let (url, _h) = serve_once(ok_response(&vec![b'x'; 5000]));
    let limits = FetchLimits {
        max_bytes: 1000,
        ..FetchLimits::default()
    };
    let err = fetch_page(&url, &limits).unwrap_err();
    assert!(matches!(err, FetchError::TooLarge(1000)), "{err}");
}

#[test]
fn a_server_that_never_answers_times_out() {
    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    let url = format!("http://{}/", listener.local_addr().unwrap());
    let _hold = thread::spawn(move || {
        let _conn = listener.accept();
        thread::sleep(Duration::from_secs(5));
    });
    let limits = FetchLimits {
        timeout: Duration::from_millis(300),
        ..FetchLimits::default()
    };
    let err = fetch_page(&url, &limits).unwrap_err();
    assert!(matches!(err, FetchError::Network(_)), "{err}");
}

#[test]
fn plain_http_to_another_machine_is_refused_before_any_connection() {
    for url in [
        "http://example.com/driveoffsets.htm",
        "ftp://example.com/x",
        "http://localhost.evil.example/x",
        "file:///etc/passwd",
    ] {
        let err = fetch_page(url, &FetchLimits::default()).unwrap_err();
        assert!(matches!(err, FetchError::NotHttps(_)), "{url}: {err}");
    }
}

#[test]
fn nothing_is_connected_to_when_the_address_is_not_reachable() {
    // Port 1 on the local machine has no listener; the error is a network error, not a hang.
    let limits = FetchLimits {
        timeout: Duration::from_secs(3),
        ..FetchLimits::default()
    };
    let err = fetch_page("http://127.0.0.1:1/", &limits).unwrap_err();
    assert!(matches!(err, FetchError::Network(_)), "{err}");
}
