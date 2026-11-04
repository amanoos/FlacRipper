//! Parsing of CTDB lookup responses. The fixtures follow the shape other clients document:
//! an XML root `ctdb` holding `entry` elements with `confidence`, `crc32` and `trackcrcs`
//! attributes. The real server's answer has not been seen yet; the first live request checks it.

use ctdb::{parse_response, ResponseError};

const HEADER: &str = "<?xml version=\"1.0\" encoding=\"UTF-8\"?>\n<ctdb xmlns=\"http://db.cuetools.net/ns/mmd-1.0#\" xmlns:ext=\"http://db.cuetools.net/ns/ext-1.0#\">\n";
const FOOTER: &str = "</ctdb>\n";

fn entry(confidence: u32, crc32: &str, crcs: &str) -> String {
    format!(
        "<entry id=\"1\" crc32=\"{crc32}\" confidence=\"{confidence}\" npar=\"8\" stride=\"5880\" \
         hasparity=\"http://p.example/x\" parity=\"AAAA\" syndrome=\"BBBB\" trackcrcs=\"{crcs}\" \
         toc=\"0:100:200\"/>\n"
    )
}

fn document(entries: &[String]) -> String {
    format!("{HEADER}{}{FOOTER}", entries.concat())
}

#[test]
fn entries_are_read_with_their_confidence_and_crcs() {
    let doc = document(&[
        entry(9, "11058cde", "a1b2c3d4 00000000 ffffffff"),
        entry(1, "83ee0755", "1 2 3"),
    ]);
    let r = parse_response(&doc, 3).unwrap();
    assert_eq!(r.track_count, 3);
    assert_eq!(r.entries.len(), 2);
    assert_eq!(r.entries[0].confidence, 9);
    assert_eq!(r.entries[0].crc32, Some(0x1105_8cde));
    assert_eq!(r.entries[0].track_crcs, [0xa1b2_c3d4, 0, 0xffff_ffff]);
    assert_eq!(r.entries[1].track_crcs, [1, 2, 3]);
}

#[test]
fn single_quotes_line_breaks_unknown_attributes_and_open_tags_are_accepted() {
    let doc = format!(
        "{HEADER}<entry\n  confidence='4'\n  trackcrcs='aa bb'\n  something_new='x'>\n</entry>\n{FOOTER}"
    );
    let r = parse_response(&doc, 2).unwrap();
    assert_eq!(r.entries.len(), 1);
    assert_eq!(r.entries[0].confidence, 4);
    assert_eq!(r.entries[0].crc32, None);
    assert_eq!(r.entries[0].track_crcs, [0xaa, 0xbb]);
}

#[test]
fn an_answer_without_entries_is_an_empty_response() {
    for doc in [
        document(&[]),
        "<ctdb xmlns=\"x\"/>".to_string(),
        "<ctdb></ctdb>".to_string(),
    ] {
        let r = parse_response(&doc, 5).unwrap();
        assert!(r.entries.is_empty(), "{doc}");
    }
}

#[test]
fn a_wrong_number_of_track_crcs_is_an_error() {
    let doc = document(&[entry(2, "11111111", "1 2")]);
    assert_eq!(
        parse_response(&doc, 3),
        Err(ResponseError::CrcCount {
            expected: 3,
            got: 2
        })
    );
}

#[test]
fn text_that_is_not_a_ctdb_answer_is_refused() {
    for doc in ["", "hello", "<html><body>404</body></html>", "{\"a\":1}"] {
        assert_eq!(
            parse_response(doc, 3),
            Err(ResponseError::NotCtdb),
            "{doc:?}"
        );
    }
}

#[test]
fn bad_values_and_missing_attributes_are_errors() {
    let bad_hex = document(&[entry(2, "11111111", "zz 2 3")]);
    assert!(matches!(
        parse_response(&bad_hex, 3),
        Err(ResponseError::BadValue(_))
    ));
    let bad_conf = document(&[
        entry(2, "11111111", "1 2 3").replace("confidence=\"2\"", "confidence=\"many\"")
    ]);
    assert!(matches!(
        parse_response(&bad_conf, 3),
        Err(ResponseError::BadValue(_))
    ));
    let no_crcs = format!("{HEADER}<entry confidence=\"2\"/>\n{FOOTER}");
    assert!(matches!(
        parse_response(&no_crcs, 3),
        Err(ResponseError::MissingAttribute(_))
    ));
    let no_conf = format!("{HEADER}<entry trackcrcs=\"1 2 3\"/>\n{FOOTER}");
    assert!(matches!(
        parse_response(&no_conf, 3),
        Err(ResponseError::MissingAttribute(_))
    ));
}

#[test]
fn a_response_cut_short_anywhere_is_an_error_never_a_shorter_answer() {
    let doc = document(&[entry(9, "11058cde", "1 2 3"), entry(1, "83ee0755", "4 5 6")]);
    let end = doc.find("</ctdb>").unwrap() + "</ctdb>".len();
    for cut in 0..end {
        if !doc.is_char_boundary(cut) {
            continue;
        }
        assert!(
            parse_response(&doc[..cut], 3).is_err(),
            "a prefix of {cut} bytes was accepted"
        );
    }
    assert!(parse_response(&doc[..end], 3).is_ok());
}

#[test]
fn an_oversized_response_is_refused() {
    let big = format!("{HEADER}{}{FOOTER}", " ".repeat(9 * 1024 * 1024));
    assert!(matches!(
        parse_response(&big, 3),
        Err(ResponseError::TooLarge(_))
    ));
}

/// A real answer from the server for the DUD1N reference disc (7 audio tracks), saved by the
/// first live lookup. The database contents are public domain.
const REAL_ANSWER: &str = include_str!("../../../tests/fixtures/ctdb/dud1n-lookup.xml");

#[test]
fn a_real_server_answer_is_read_correctly() {
    let r = parse_response(REAL_ANSWER, 7).unwrap();
    assert_eq!(r.entries.len(), 1);
    let e = &r.entries[0];
    assert_eq!(e.confidence, 32);
    assert_eq!(e.crc32, Some(0x2d08_2750));
    assert_eq!(
        e.track_crcs,
        [
            0x4b3d_f1de,
            0xa410_9ef1,
            0x5c30_ed5d,
            0xda3f_ded0,
            0x31f6_beae,
            0x1ad5_136d,
            0xc3a9_a2db
        ]
    );
}

#[test]
fn a_real_answer_for_a_disc_of_another_size_is_refused() {
    assert_eq!(
        parse_response(REAL_ANSWER, 6),
        Err(ResponseError::CrcCount {
            expected: 6,
            got: 7
        })
    );
}
