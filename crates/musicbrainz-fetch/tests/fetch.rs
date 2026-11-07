//! The MusicBrainz request against a throwaway local server: no internet is used.
//!
//! The contact in these tests is invented; the owner's own contact is never stored in the
//! repository.

use std::io::{Read, Write};
use std::net::TcpListener;
use std::thread;
use std::time::Duration;

use musicbrainz_fetch::{
    fetch_lookup, fetch_text, Contact, ContactError, FetchError, FetchLimits, LOOKUP_PREFIX,
};

#[test]
fn the_built_in_contact_is_the_projects_web_page_and_names_no_person() {
    let c = Contact::project();
    assert_eq!(c.as_str(), "https://github.com/amanoos/FlacRipper");
    assert_eq!(
        Contact::new(musicbrainz_fetch::PROJECT_CONTACT),
        Ok(c.clone())
    );
    assert!(!c.as_str().contains('@'), "no e-mail address");
    let agent = c.user_agent();
    assert!(
        agent.starts_with("flacripper-discovery/")
            && agent.ends_with("( https://github.com/amanoos/FlacRipper )"),
        "{agent}"
    );
}

fn contact() -> Contact {
    Contact::new("Test User, https://example.org/test").unwrap()
}

fn serve_once(response: Vec<u8>) -> (String, thread::JoinHandle<String>) {
    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    let url = format!(
        "http://{}/ws/2/discid/x?fmt=json",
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
        "HTTP/1.1 200 OK\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n",
        body.len()
    )
    .into_bytes();
    r.extend_from_slice(body);
    r
}

#[test]
fn the_contact_must_say_who_to_reach_and_be_one_clean_line() {
    assert!(Contact::new("Test User, https://example.org/test").is_ok());
    assert!(Contact::new("someone@example.org").is_ok());
    assert_eq!(Contact::new(""), Err(ContactError::Empty));
    assert_eq!(Contact::new("   "), Err(ContactError::Empty));
    assert_eq!(Contact::new("Test User"), Err(ContactError::NoWayToReach));
    assert_eq!(
        Contact::new("Test User https://x.example\r\nX-Evil: 1"),
        Err(ContactError::Control)
    );
    assert_eq!(
        Contact::new(&format!("https://x.example/{}", "a".repeat(300))),
        Err(ContactError::TooLong)
    );
}

#[test]
fn the_request_names_the_tool_and_the_contact_and_nothing_else() {
    let (url, request) = serve_once(ok_response(br#"{"releases": []}"#));
    let text = fetch_text(&url, &contact(), &FetchLimits::default()).unwrap();
    assert_eq!(text, r#"{"releases": []}"#);

    let request = request.join().unwrap();
    assert!(
        request.starts_with("GET /ws/2/discid/x?fmt=json HTTP/1.1"),
        "{request}"
    );
    let lower = request.to_lowercase();
    assert!(
        lower.contains(&format!(
            "user-agent: flacripper-discovery/{} ( test user, https://example.org/test )",
            env!("CARGO_PKG_VERSION")
        )),
        "{request}"
    );
    assert!(lower.contains("accept: application/json"), "{request}");
    assert!(!lower.contains("cookie"), "{request}");
    assert!(!lower.contains("authorization"), "{request}");
}

#[test]
fn an_error_status_a_redirect_and_a_non_text_answer_are_refused() {
    let (url, _r) = serve_once(
        b"HTTP/1.1 503 Service Unavailable\r\nContent-Length: 0\r\nConnection: close\r\n\r\n"
            .to_vec(),
    );
    assert!(matches!(
        fetch_text(&url, &contact(), &FetchLimits::default()),
        Err(FetchError::Status { status: 503, .. })
    ));
    let (url, _r) = serve_once(
        b"HTTP/1.1 302 Found\r\nLocation: https://elsewhere.example/x\r\nContent-Length: 0\r\nConnection: close\r\n\r\n"
            .to_vec(),
    );
    assert!(fetch_text(&url, &contact(), &FetchLimits::default()).is_err());
    let (url, _r) = serve_once(ok_response(&[0xff, 0xfe]));
    assert!(matches!(
        fetch_text(&url, &contact(), &FetchLimits::default()),
        Err(FetchError::NotText)
    ));
}

#[test]
fn a_rejected_request_reports_what_the_server_said() {
    let body = br#"{"error":"Invalid inc parameter: discids"}"#;
    let mut response = format!(
        "HTTP/1.1 400 Bad Request
Content-Type: application/json
Content-Length: {}
Connection: close

",
        body.len()
    )
    .into_bytes();
    response.extend_from_slice(body);
    let (url, _r) = serve_once(response);
    let err = fetch_text(&url, &contact(), &FetchLimits::default()).unwrap_err();
    assert!(matches!(err, FetchError::Status { status: 400, .. }));
    assert!(err.to_string().contains("Invalid inc parameter"), "{err}");
}

#[test]
fn an_oversized_answer_is_refused() {
    let (url, _r) = serve_once(ok_response(&vec![b'x'; 5_000]));
    let limits = FetchLimits {
        timeout: Duration::from_secs(5),
        max_bytes: 1_000,
    };
    assert!(matches!(
        fetch_text(&url, &contact(), &limits),
        Err(FetchError::TooLarge(1_000))
    ));
}

#[test]
fn plain_http_to_another_machine_is_refused_without_a_connection() {
    for url in [
        "http://musicbrainz.org/ws/2/discid/x",
        "http://example.com/x",
        "http://localhost.evil.example/x",
    ] {
        assert!(
            matches!(
                fetch_text(url, &contact(), &FetchLimits::default()),
                Err(FetchError::NotHttps(_))
            ),
            "{url}"
        );
    }
}

#[test]
fn a_lookup_may_only_go_to_the_disc_id_service() {
    assert_eq!(LOOKUP_PREFIX, "https://musicbrainz.org/ws/2/discid/");
    for url in [
        "https://example.com/ws/2/discid/x",
        "https://musicbrainz.org.evil.example/ws/2/discid/x",
        "https://musicbrainz.org/ws/2/release/x",
        "http://musicbrainz.org/ws/2/discid/x",
        "http://127.0.0.1:9/ws/2/discid/x",
    ] {
        assert!(
            matches!(
                fetch_lookup(url, &contact(), &FetchLimits::default()),
                Err(FetchError::NotMusicBrainz(_))
            ),
            "{url}"
        );
    }
}

#[test]
fn a_release_fetch_refuses_any_address_outside_the_release_service() {
    for url in [
        "https://musicbrainz.org/ws/2/discid/x",
        "https://musicbrainz.org/ws/2/release-group/x",
        "https://musicbrainz.org/ws/2/release",
        "https://example.org/ws/2/release/x",
        "http://musicbrainz.org/ws/2/release/x",
    ] {
        assert!(
            matches!(
                musicbrainz_fetch::fetch_release(url, &contact(), &FetchLimits::default()),
                Err(FetchError::NotMusicBrainz(_))
            ),
            "{url}"
        );
    }
}
