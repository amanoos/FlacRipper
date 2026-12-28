//! Sound profiles: strict reading, the built-in ones, the list and the configuration hash.

use std::fs;

use enhance::{
    built_in_profiles, config_hash, list_profiles, Filter, Profile, ProfileError, CEILING_DBFS,
};
use flac_output::BitDepth;
use serde_json::{json, Value};

/// The example in the spec.
fn warm() -> Value {
    json!({
        "schema_version": 1, "id": "my-warm", "name": "Warm", "input_gain_db": -3.0,
        "eq": [
            { "type": "low_shelf", "frequency_hz": 80.0, "gain_db": 1.0, "q": 0.7 },
            { "type": "peaking", "frequency_hz": 250.0, "gain_db": 0.5, "q": 1.0 },
            { "type": "high_shelf", "frequency_hz": 8000.0, "gain_db": 0.5, "q": 0.7 }
        ],
        "output_gain_db": 0.0
    })
}

fn parse(v: &Value) -> Result<Profile, ProfileError> {
    Profile::parse(&v.to_string())
}

/// `warm()` with the value at `pointer` replaced.
fn with(pointer: &str, value: Value) -> Value {
    let mut v = warm();
    *v.pointer_mut(pointer).expect(pointer) = value;
    v
}

fn error(v: &Value) -> String {
    parse(v).expect_err(&v.to_string()).to_string()
}

#[test]
fn the_built_in_profiles_have_the_values_in_the_spec() {
    let all = built_in_profiles();
    let ids: Vec<_> = all.iter().map(|p| p.id.as_str()).collect();
    assert_eq!(ids, ["reference", "warm", "detail"]);
    assert!(all[0].is_neutral() && all[0].eq.is_empty());

    let spec_warm = parse(&warm()).unwrap();
    assert_eq!(all[1].eq, spec_warm.eq);
    assert_eq!((all[1].input_gain_db, all[1].output_gain_db), (-3.0, 0.0));

    let detail: Vec<_> = all[2]
        .eq
        .iter()
        .map(|b| (b.filter, b.frequency_hz, b.gain_db, b.q))
        .collect();
    assert_eq!(
        detail,
        [
            (Filter::Peaking, 3000.0, 1.0, 0.8),
            (Filter::HighShelf, 9000.0, 1.5, 0.7)
        ]
    );
    assert!(!all[1].is_neutral() && !all[2].is_neutral());
    // Each passes the checks a file has to pass, and survives being written and read.
    for p in all {
        assert_eq!(
            Profile::parse(&serde_json::to_string(&p).unwrap()).unwrap(),
            p
        );
    }
}

#[test]
fn a_value_out_of_range_or_of_the_wrong_type_is_refused_by_name() {
    let cases = [
        (
            "/input_gain_db",
            "input_gain_db",
            vec![json!(-24.1), json!(12.1), json!("3"), json!(null)],
        ),
        (
            "/output_gain_db",
            "output_gain_db",
            vec![json!(-25), json!(13), json!(true)],
        ),
        (
            "/eq/1/frequency_hz",
            "eq[1].frequency_hz",
            vec![json!(19.9), json!(20001), json!("80")],
        ),
        (
            "/eq/1/gain_db",
            "eq[1].gain_db",
            vec![json!(-12.1), json!(12.1), json!([]), json!(null)],
        ),
        (
            "/eq/2/q",
            "eq[2].q",
            vec![json!(0.09), json!(10.1), json!(0), json!({})],
        ),
        (
            "/eq/0/type",
            "eq[0].type",
            vec![json!("LowShelf"), json!("allpass"), json!(1)],
        ),
        ("/eq", "eq", vec![json!("none"), json!({}), json!(null)]),
        (
            "/id",
            "id",
            vec![
                json!(""),
                json!("Has Space"),
                json!("../up"),
                json!("a".repeat(41)),
                json!(5),
            ],
        ),
        (
            "/name",
            "name",
            vec![
                json!(" "),
                json!("two\nlines"),
                json!("n".repeat(81)),
                json!(5),
            ],
        ),
        (
            "/schema_version",
            "schema_version",
            vec![json!(0), json!(2), json!("1"), json!(1.5)],
        ),
    ];
    for (pointer, field, values) in cases {
        for value in values {
            let e = error(&with(pointer, value.clone()));
            assert!(e.contains(field), "{pointer} = {value}: {e}");
        }
    }
}

#[test]
fn the_limits_themselves_are_allowed() {
    for (pointer, values) in [
        ("/input_gain_db", [-24.0, 12.0]),
        ("/output_gain_db", [-24.0, 12.0]),
        ("/eq/0/frequency_hz", [20.0, 20_000.0]),
        ("/eq/0/gain_db", [-12.0, 12.0]),
        ("/eq/0/q", [0.1, 10.0]),
    ] {
        for value in values {
            parse(&with(pointer, json!(value))).unwrap();
        }
    }
    parse(&with("/input_gain_db", json!(-3))).expect("a whole number is a number");
}

#[test]
fn unknown_missing_and_repeated_keys_are_refused_by_name() {
    let mut v = warm();
    v["saturation"] = json!({});
    assert!(error(&v).contains("saturation"));
    let mut v = warm();
    v["eq"][0]["enabled"] = json!(true);
    assert!(error(&v).contains("enabled"));
    for key in [
        "schema_version",
        "id",
        "name",
        "input_gain_db",
        "eq",
        "output_gain_db",
    ] {
        let mut v = warm();
        v.as_object_mut().unwrap().remove(key);
        assert!(error(&v).contains(key), "{key}");
    }
    for key in ["type", "frequency_hz", "gain_db", "q"] {
        let mut v = warm();
        v["eq"][0].as_object_mut().unwrap().remove(key);
        assert!(error(&v).contains(key), "{key}");
    }
    let twice = warm().to_string().replacen('{', "{\"id\":\"other\",", 1);
    assert!(Profile::parse(&twice)
        .unwrap_err()
        .to_string()
        .contains("id"));
    for text in ["", "[]", "3", "{", "null"] {
        assert!(Profile::parse(text).is_err(), "{text}");
    }
}

#[test]
fn ten_bands_are_allowed_and_eleven_are_not() {
    let band = json!({ "type": "peaking", "frequency_hz": 100, "gain_db": 1, "q": 1 });
    parse(&with("/eq", json!(vec![band.clone(); 10]))).unwrap();
    let e = error(&with("/eq", json!(vec![band; 11])));
    assert!(e.contains("eq") && e.contains("11"), "{e}");
}

#[test]
fn a_filter_without_a_gain_refuses_one_instead_of_ignoring_it() {
    for kind in ["low_pass", "high_pass", "notch", "band_pass"] {
        let band = json!({ "type": kind, "frequency_hz": 100, "q": 0.7 });
        let p = parse(&with("/eq", json!([band]))).unwrap();
        assert_eq!(p.eq[0].gain_db, 0.0);
        let mut with_gain = band;
        with_gain["gain_db"] = json!(3);
        assert!(error(&with("/eq", json!([with_gain]))).contains("eq[0].gain_db"));
    }
}

#[test]
fn a_profile_that_changes_nothing_is_neutral() {
    let mut v = with("/input_gain_db", json!(0));
    v["eq"] = json!([]);
    assert!(parse(&v).unwrap().is_neutral());
    v["eq"] = json!([{ "type": "peaking", "frequency_hz": 100, "gain_db": 0, "q": 1 }]);
    assert!(parse(&v).unwrap().is_neutral());

    v["eq"] = json!([{ "type": "notch", "frequency_hz": 100, "q": 1 }]);
    assert!(!parse(&v).unwrap().is_neutral(), "a notch filters");
    v["eq"] = json!([]);
    v["output_gain_db"] = json!(-0.1);
    assert!(!parse(&v).unwrap().is_neutral());
}

#[test]
fn a_byte_order_mark_is_accepted() {
    Profile::parse(&format!("\u{feff}{}", warm())).unwrap();
}

#[test]
fn the_hash_follows_the_processing_and_nothing_else() {
    let hash = |v: &Value| config_hash(&parse(v).unwrap(), BitDepth::TwentyFour, CEILING_DBFS);
    let base = hash(&warm());
    assert_eq!(base.len(), 64);

    let reordered = r#"{ "output_gain_db": 0, "eq": [
        {"q":0.70,"gain_db":1,"frequency_hz":8e1,"type":"low_shelf"},
        {"q":1,"gain_db":0.5,"frequency_hz":250,"type":"peaking"},
        {"q":0.7,"gain_db":0.5,"frequency_hz":8000,"type":"high_shelf"}],
        "input_gain_db": -3, "name": "Another name", "id": "another-id", "schema_version": 1 }"#;
    let p = Profile::parse(reordered).unwrap();
    assert_eq!(config_hash(&p, BitDepth::TwentyFour, CEILING_DBFS), base);
    assert_eq!(hash(&with("/output_gain_db", json!(-0.0))), base);

    let mut swapped = warm();
    swapped["eq"].as_array_mut().unwrap().swap(0, 1);
    let mut others = vec![swapped];
    for (pointer, value) in [
        ("/input_gain_db", json!(-3.1)),
        ("/output_gain_db", json!(0.1)),
        ("/eq/0/type", json!("high_shelf")),
        ("/eq/0/frequency_hz", json!(80.5)),
        ("/eq/0/gain_db", json!(1.01)),
        ("/eq/0/q", json!(0.71)),
    ] {
        others.push(with(pointer, value));
    }
    let mut seen = vec![base.clone()];
    seen.extend(others.iter().map(hash));
    let p = parse(&warm()).unwrap();
    seen.push(config_hash(&p, BitDepth::Sixteen, CEILING_DBFS));
    seen.push(config_hash(&p, BitDepth::TwentyFour, -2.0));
    let count = seen.len();
    seen.sort();
    seen.dedup();
    assert_eq!(seen.len(), count, "every change gives its own hash");
}

#[test]
fn own_profiles_are_listed_after_the_built_in_ones_and_bad_ones_with_the_reason() {
    let dir = std::env::temp_dir().join(format!("enhance-profiles-{}", std::process::id()));
    let _ = fs::remove_dir_all(&dir);
    assert_eq!(list_profiles(&dir).len(), 3, "no folder, only the built-in");

    fs::create_dir_all(&dir).unwrap();
    let id = |id: &str| with("/id", json!(id)).to_string();
    fs::write(dir.join("a.json"), id("mine")).unwrap();
    fs::write(dir.join("b.JSON"), id("mine")).unwrap();
    fs::write(dir.join("c.json"), id("warm")).unwrap();
    fs::write(dir.join("d.json"), "{ not json").unwrap();
    fs::write(dir.join("e.json"), vec![b' '; 70_000]).unwrap();
    fs::write(dir.join("notes.txt"), "not a profile").unwrap();

    let list = list_profiles(&dir);
    let _ = fs::remove_dir_all(&dir);
    assert!(list[..3]
        .iter()
        .all(|l| l.file.is_none() && l.profile.is_ok()));
    let own: Vec<_> = list[3..]
        .iter()
        .map(|l| {
            let result = match &l.profile {
                Ok(p) => p.id.clone(),
                Err(e) => e.to_string(),
            };
            (l.file.clone().unwrap(), result)
        })
        .collect();
    let expected = [
        ("a.json", "mine"),
        ("b.JSON", "already used by a.json"),
        ("c.json", "built-in"),
        ("d.json", "not a valid sound profile"),
        ("e.json", "too large"),
    ];
    assert_eq!(own.len(), expected.len(), "{own:?}");
    for ((file, result), (want_file, want)) in own.iter().zip(expected) {
        assert_eq!(file, want_file);
        assert!(result.contains(want), "{file}: {result}");
    }
}

#[test]
fn the_example_in_the_document_can_be_used_as_it_is() {
    let doc = include_str!("../../../docs/enhanced-flac.md");
    let example = doc.split("```json").nth(1).unwrap();
    let p = Profile::parse(example.split("```").next().unwrap()).unwrap();
    assert_eq!((p.id.as_str(), p.eq.len()), ("less-bass", 2));
    for built_in in built_in_profiles() {
        assert!(doc.contains(&format!("| `{}` |", built_in.id)));
    }
}
