//! Windows-safe names and the folder layout.

use std::path::{Component, Path, PathBuf};

use metadata::{
    check_path_length, flac_relative_path, flat_flac_name, parse_metadata, safe_component, Album,
};

fn album(json_extra: &str, tracks: &str) -> Album {
    let text = format!(
        r#"{{"title":"His Definitive Greatest Hits","artist":"B. B. King",{json_extra}"tracks":[{tracks}]}}"#
    );
    parse_metadata(&text, &[1, 2]).unwrap()
}

fn two_tracks() -> &'static str {
    r#"{"number":1,"title":"The Thrill Is Gone"},{"number":2,"title":"Paying The Cost To Be The Boss"}"#
}

#[test]
fn characters_windows_forbids_are_replaced() {
    assert_eq!(
        safe_component("AC/DC: Live? <Best> \"of\" | * \\", 80),
        "AC_DC_ Live_ _Best_ _of_ _ _ _"
    );
}

#[test]
fn control_characters_are_replaced() {
    assert_eq!(safe_component("a\u{0}b\u{1f}c\u{7f}d", 80), "a_b_c_d");
}

#[test]
fn trailing_dots_and_spaces_go_and_nothing_empty_is_returned() {
    assert_eq!(safe_component("Title. . ", 80), "Title");
    assert_eq!(safe_component("  padded  ", 80), "padded");
    for empty in ["", "   ", "...", ". .", "\u{0}"] {
        let got = safe_component(empty, 80);
        assert!(
            !got.is_empty() && got.chars().all(|c| c == '_'),
            "{empty:?} gave {got:?}"
        );
    }
}

#[test]
fn windows_device_names_get_a_suffix_but_similar_names_do_not() {
    for (input, expected) in [
        ("CON", "CON_"),
        ("con", "con_"),
        ("Aux", "Aux_"),
        ("NUL", "NUL_"),
        ("PRN", "PRN_"),
        ("COM1", "COM1_"),
        ("lpt9", "lpt9_"),
        ("CON.txt", "CON_.txt"),
    ] {
        assert_eq!(safe_component(input, 80), expected, "{input}");
    }
    for fine in [
        "CONSOLE",
        "COM10",
        "COMET",
        "COM0",
        "LPT",
        "Cons",
        "AUXILIARY",
    ] {
        assert_eq!(safe_component(fine, 80), fine, "{fine}");
    }
}

#[test]
fn long_text_is_cut_on_a_character_boundary_without_a_trailing_dot() {
    let long = "x".repeat(300);
    assert_eq!(safe_component(&long, 100).chars().count(), 100);
    let wide = "\u{65e5}".repeat(300);
    assert_eq!(safe_component(&wide, 50).chars().count(), 50);
    // A cut that would end in a dot or a space does not.
    let tricky = format!("{}. . .", "y".repeat(98));
    let got = safe_component(&tricky, 100);
    assert!(!got.ends_with('.') && !got.ends_with(' '), "{got:?}");
}

#[test]
fn text_that_is_fine_is_left_exactly_as_it_is() {
    for s in [
        "B. B. King",
        "Sigur R\u{f3}s - Hopp\u{ed}polla \u{2665}",
        "Track (live) [2024 remaster] #1 & more",
    ] {
        assert_eq!(safe_component(s, 100), s);
    }
}

#[test]
fn the_layout_is_artist_then_year_and_album_then_numbered_title() {
    let a = album(r#""date":"1999-05-04","#, two_tracks());
    assert_eq!(
        flac_relative_path(Path::new("out"), &a, 1).unwrap(),
        PathBuf::from("B. B. King")
            .join("1999 - His Definitive Greatest Hits")
            .join("01 - The Thrill Is Gone.flac")
    );
    assert_eq!(
        flac_relative_path(Path::new("out"), &a, 2)
            .unwrap()
            .file_name()
            .unwrap(),
        "02 - Paying The Cost To Be The Boss.flac"
    );
    assert!(flac_relative_path(Path::new("out"), &a, 9).is_none());
}

#[test]
fn without_a_date_there_is_no_year_part() {
    let a = album("", two_tracks());
    assert_eq!(
        flac_relative_path(Path::new("out"), &a, 1).unwrap(),
        PathBuf::from("B. B. King")
            .join("His Definitive Greatest Hits")
            .join("01 - The Thrill Is Gone.flac")
    );
}

#[test]
fn a_multi_disc_album_gets_a_disc_folder_and_a_single_disc_does_not() {
    let two = album(r#""disc":2,"disc_total":2,"#, two_tracks());
    let p = flac_relative_path(Path::new("out"), &two, 1).unwrap();
    assert!(p.to_string_lossy().contains("Disc 2"), "{p:?}");
    let one = album(r#""disc":1,"disc_total":1,"#, two_tracks());
    assert!(!flac_relative_path(Path::new("out"), &one, 1)
        .unwrap()
        .to_string_lossy()
        .contains("Disc"));
}

#[test]
fn the_album_folder_is_artist_then_year_and_album_and_a_disc_folder_only_for_several_discs() {
    use metadata::album_folder_relative;
    let one = album(r#""date":"1999-05-04","#, two_tracks());
    assert_eq!(
        album_folder_relative(&one),
        PathBuf::from("B. B. King").join("1999 - His Definitive Greatest Hits")
    );
    let two = album(r#""date":"1999","disc":2,"disc_total":2,"#, two_tracks());
    assert_eq!(
        album_folder_relative(&two),
        PathBuf::from("B. B. King")
            .join("1999 - His Definitive Greatest Hits")
            .join("Disc 2")
    );
    // The FLAC path is that folder plus the file name, so the two can never disagree.
    assert_eq!(
        flac_relative_path(Path::new("out"), &two, 1)
            .unwrap()
            .parent()
            .unwrap(),
        album_folder_relative(&two)
    );
}

#[test]
fn the_album_folder_is_made_safe_for_windows_and_stays_inside_the_output_folder() {
    use metadata::album_folder_relative;
    let text =
        r#"{"title":"AC/DC: Live? <Best>","artist":"..","tracks":[{"number":1,"title":"x"}]}"#;
    let a = parse_metadata(text, &[1]).unwrap();
    let p = album_folder_relative(&a);
    assert!(
        p.components().all(|c| matches!(c, Component::Normal(_))),
        "{p:?}"
    );
    let s = p.to_string_lossy();
    for bad in ['<', '>', ':', '?', '"', '|', '*'] {
        assert!(!s.contains(bad), "{s}");
    }
}

#[test]
fn an_unnamed_disc_gets_its_own_folder_named_after_its_disc_id() {
    use metadata::unknown_album_folder;
    assert_eq!(
        unknown_album_folder("5c109116ee66"),
        PathBuf::from("Unknown Album - 5c109116ee66")
    );
    assert_ne!(unknown_album_folder("aaa"), unknown_album_folder("bbb"));
    let nasty = unknown_album_folder("../x:y");
    assert_eq!(nasty.components().count(), 1, "{nasty:?}");
    assert!(
        matches!(nasty.components().next(), Some(Component::Normal(_))),
        "{nasty:?}"
    );
}

#[test]
fn the_flat_layout_is_the_name_used_today() {
    assert_eq!(flat_flac_name(2), "track02.flac");
    assert_eq!(flat_flac_name(15), "track15.flac");
}

#[test]
fn no_text_can_make_the_path_leave_its_folder() {
    let nasty = [
        "..",
        "../../evil",
        "C:\\Windows\\System32",
        "\\\\server\\share",
        "a/../b",
        "/etc/passwd",
        "con",
        ".",
        "AC/DC",
    ];
    for artist in nasty {
        for title in nasty {
            let json = format!(
                r#"{{"title":{},"artist":{},"tracks":[{{"number":1,"title":{}}},{{"number":2,"title":"x"}}]}}"#,
                serde_json::to_string(title).unwrap(),
                serde_json::to_string(artist).unwrap(),
                serde_json::to_string(title).unwrap(),
            );
            let a = parse_metadata(&json, &[1, 2]).unwrap();
            let p = flac_relative_path(Path::new("out"), &a, 1).unwrap();
            assert!(p.is_relative(), "{p:?}");
            for c in p.components() {
                assert!(
                    matches!(c, Component::Normal(_)),
                    "{artist:?}/{title:?} gave {p:?}"
                );
            }
            assert_eq!(p.components().count(), 3, "{artist:?}/{title:?} gave {p:?}");
        }
    }
}

#[test]
fn a_path_that_would_be_too_long_is_refused_with_the_numbers() {
    let out = Path::new("E:\\Music");
    let rel = PathBuf::from("a").join("b").join("c.flac");
    assert!(check_path_length(out, &rel).is_ok());
    let long_out = PathBuf::from(format!("E:\\{}", "d".repeat(230)));
    let err = check_path_length(&long_out, &rel).unwrap_err().to_string();
    assert!(err.contains("240"), "{err}");
    assert!(
        err.contains("--layout flat") || err.contains("shorter"),
        "{err}"
    );
}
