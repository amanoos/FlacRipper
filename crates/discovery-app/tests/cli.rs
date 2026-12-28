use std::process::Command;

fn discovery() -> Command {
    Command::new(env!("CARGO_BIN_EXE_discovery"))
}

#[test]
fn help_exits_successfully_and_names_the_tool() {
    let out = discovery().arg("--help").output().expect("run discovery");
    assert!(out.status.success(), "status: {:?}", out.status);
    let text = String::from_utf8_lossy(&out.stdout);
    assert!(text.contains("discovery"), "help output was: {text}");
    assert!(
        text.to_lowercase().contains("read-only"),
        "help output was: {text}"
    );
    assert!(text.contains("probe"), "help output was: {text}");
}

#[test]
fn probe_with_an_invalid_drive_is_a_usage_error() {
    let out = discovery()
        .args(["probe", "--drive", "12"])
        .output()
        .expect("run discovery");
    assert_eq!(out.status.code(), Some(2));
    let err = String::from_utf8_lossy(&out.stderr);
    assert!(err.contains("not a drive letter"), "stderr was: {err}");
}

#[test]
fn probe_drive_is_optional_and_documented_as_probing_every_drive() {
    let out = discovery()
        .args(["probe", "--help"])
        .output()
        .expect("run discovery");
    assert!(out.status.success());
    let text = String::from_utf8_lossy(&out.stdout);
    assert!(text.contains("--drive"), "help was: {text}");
    assert!(text.contains("every optical drive"), "help was: {text}");
}

#[test]
fn read_test_requires_a_drive_and_a_track() {
    let out = discovery()
        .arg("read-test")
        .output()
        .expect("run discovery");
    assert_eq!(out.status.code(), Some(2));
    let err = String::from_utf8_lossy(&out.stderr);
    assert!(err.contains("--track"), "stderr was: {err}");
    assert!(err.contains("--drive"), "stderr was: {err}");
}

#[test]
fn read_test_rejects_track_zero_and_numbers_above_99() {
    for bad in ["0", "100"] {
        let out = discovery()
            .args(["read-test", "--drive", "G", "--track", bad])
            .output()
            .expect("run discovery");
        assert_eq!(out.status.code(), Some(2), "track {bad}");
    }
}

#[test]
fn read_test_help_documents_output_and_overwrite() {
    let out = discovery()
        .args(["read-test", "--help"])
        .output()
        .expect("run discovery");
    assert!(out.status.success());
    let text = String::from_utf8_lossy(&out.stdout);
    assert!(text.contains("--overwrite"), "help was: {text}");
    assert!(text.contains("--out"), "help was: {text}");
}

#[test]
fn report_requires_a_drive() {
    let out = discovery().arg("report").output().expect("run discovery");
    assert_eq!(out.status.code(), Some(2));
    let err = String::from_utf8_lossy(&out.stderr);
    assert!(err.contains("--drive"), "stderr was: {err}");
}

#[test]
fn report_help_documents_media_label_and_output_directory() {
    let out = discovery()
        .args(["report", "--help"])
        .output()
        .expect("run discovery");
    assert!(out.status.success());
    let text = String::from_utf8_lossy(&out.stdout);
    assert!(text.contains("--media"), "help was: {text}");
    assert!(text.contains("--out"), "help was: {text}");
}

#[test]
fn read_test_repeat_needs_between_two_and_twenty_passes() {
    for bad in ["0", "1", "21"] {
        let out = discovery()
            .args(["read-test", "--drive", "G", "--track", "1", "--repeat", bad])
            .output()
            .expect("run discovery");
        assert_eq!(out.status.code(), Some(2), "--repeat {bad}");
    }
}

#[test]
fn read_test_sectors_must_be_positive() {
    let out = discovery()
        .args([
            "read-test",
            "--drive",
            "G",
            "--track",
            "1",
            "--sectors",
            "0",
        ])
        .output()
        .expect("run discovery");
    assert_eq!(out.status.code(), Some(2));
}

#[test]
fn report_help_documents_the_repeat_read_options() {
    let out = discovery()
        .args(["report", "--help"])
        .output()
        .expect("run discovery");
    let text = String::from_utf8_lossy(&out.stdout);
    for flag in ["--repeat-track", "--repeat-passes", "--repeat-sectors"] {
        assert!(text.contains(flag), "{flag} missing from: {text}");
    }
}

#[test]
fn report_repeat_passes_needs_between_two_and_twenty() {
    let out = discovery()
        .args([
            "report",
            "--drive",
            "G",
            "--repeat-track",
            "1",
            "--repeat-passes",
            "1",
        ])
        .output()
        .expect("run discovery");
    assert_eq!(out.status.code(), Some(2));
}

#[test]
fn report_help_documents_the_offsets_file_option() {
    let out = discovery()
        .args(["report", "--help"])
        .output()
        .expect("run discovery");
    let text = String::from_utf8_lossy(&out.stdout);
    assert!(text.contains("--offsets-file"), "help was: {text}");
}

#[test]
fn an_invalid_offsets_file_is_rejected_before_the_drive_is_touched() {
    let path = std::env::temp_dir().join(format!(
        "flacripper-bad-offsets-{}.json",
        std::process::id()
    ));
    std::fs::write(&path, "not json").unwrap();
    let out = discovery()
        .args(["report", "--drive", "G", "--offsets-file"])
        .arg(&path)
        .output()
        .expect("run discovery");
    std::fs::remove_file(&path).unwrap();
    assert_eq!(out.status.code(), Some(2));
    let err = String::from_utf8_lossy(&out.stderr);
    assert!(err.contains("not valid JSON"), "stderr was: {err}");
}

#[test]
fn report_help_documents_the_cache_test_option() {
    let out = discovery()
        .args(["report", "--help"])
        .output()
        .expect("run discovery");
    let text = String::from_utf8_lossy(&out.stdout);
    assert!(text.contains("--cache-trials"), "help was: {text}");
}

#[test]
fn the_cache_test_needs_between_three_and_twenty_trials() {
    for bad in ["0", "2", "21"] {
        let out = discovery()
            .args(["report", "--drive", "G", "--cache-trials", bad])
            .output()
            .expect("run discovery");
        assert_eq!(out.status.code(), Some(2), "--cache-trials {bad}");
    }
}

#[test]
fn report_help_documents_the_edge_and_overlap_options() {
    let out = discovery()
        .args(["report", "--help"])
        .output()
        .expect("run discovery");
    let text = String::from_utf8_lossy(&out.stdout);
    assert!(text.contains("--skip-edge-probes"), "help was: {text}");
    assert!(text.contains("--overlap-repeats"), "help was: {text}");
}

#[test]
fn the_overlap_test_needs_between_one_and_ten_repeats() {
    for bad in ["0", "11"] {
        let out = discovery()
            .args(["report", "--drive", "G", "--overlap-repeats", bad])
            .output()
            .expect("run discovery");
        assert_eq!(out.status.code(), Some(2), "--overlap-repeats {bad}");
    }
}

#[test]
fn rip_help_documents_its_options_and_what_secure_means() {
    let out = discovery()
        .args(["rip", "--help"])
        .output()
        .expect("run discovery");
    assert!(out.status.success());
    let text = String::from_utf8_lossy(&out.stdout);
    for flag in [
        "--drive",
        "--track",
        "--out",
        "--overwrite",
        "--offset",
        "--max-reads",
        "--media",
    ] {
        assert!(text.contains(flag), "help was: {text}");
    }
    assert!(text.contains("at least twice"), "help was: {text}");
    assert!(text.contains("unvalidated"), "help was: {text}");
}

#[test]
fn rip_needs_a_drive_and_a_track() {
    for args in [["rip", "--track", "1"], ["rip", "--drive", "G:"]] {
        let out = discovery().args(args).output().expect("run discovery");
        assert_eq!(out.status.code(), Some(2), "{args:?}");
    }
}

#[test]
fn rip_limits_the_read_count_and_rejects_a_bad_drive() {
    for extra in [["--max-reads", "2"], ["--max-reads", "65"]] {
        let out = discovery()
            .args(["rip", "--drive", "G:", "--track", "1"])
            .args(extra)
            .output()
            .expect("run discovery");
        assert_eq!(out.status.code(), Some(2), "{extra:?}");
    }
    let out = discovery()
        .args(["rip", "--drive", "12", "--track", "1"])
        .output()
        .expect("run discovery");
    assert_eq!(out.status.code(), Some(2));
    assert!(String::from_utf8_lossy(&out.stderr).contains("not a drive letter"));
}

#[test]
fn rip_accepts_a_negative_offset_as_an_argument() {
    // Parsing succeeds; the run then fails to open the drive, which is exit code 3, not 2.
    let out = discovery()
        .args(["rip", "--drive", "Q:", "--track", "1", "--offset", "-30"])
        .output()
        .expect("run discovery");
    assert_ne!(out.status.code(), Some(2), "{:?}", out.stderr);
}

#[test]
fn report_help_documents_online_lookups_and_that_nothing_is_fetched_without_it() {
    let out = discovery()
        .args(["report", "--help"])
        .output()
        .expect("run discovery");
    assert!(out.status.success());
    let text = String::from_utf8_lossy(&out.stdout);
    assert!(text.contains("--online-lookups"), "help was: {text}");
    assert!(text.contains("no network request"), "help was: {text}");
    assert!(text.contains("copyrighted"), "help was: {text}");
}

#[test]
fn online_lookups_cannot_be_combined_with_an_offsets_file() {
    let out = discovery()
        .args([
            "report",
            "--drive",
            "G:",
            "--online-lookups",
            "--offsets-file",
            "list.json",
        ])
        .output()
        .expect("run discovery");
    assert_eq!(out.status.code(), Some(2));
    let err = String::from_utf8_lossy(&out.stderr);
    assert!(err.contains("cannot be used with"), "stderr was: {err}");
}

#[test]
fn rip_help_documents_all() {
    let out = discovery()
        .args(["rip", "--help"])
        .output()
        .expect("run discovery");
    let text = String::from_utf8_lossy(&out.stdout);
    assert!(text.contains("--all"), "help was: {text}");
    assert!(text.contains("every audio track"), "help was: {text}");
}

#[test]
fn rip_takes_a_track_or_all_but_not_both_and_not_neither() {
    for args in [
        vec!["rip", "--drive", "G:"],
        vec!["rip", "--drive", "G:", "--all", "--track", "2"],
    ] {
        let out = discovery().args(&args).output().expect("run discovery");
        assert_eq!(out.status.code(), Some(2), "{args:?}");
    }
    // --all alone parses; the run then fails to open a drive that does not exist (exit 3).
    let out = discovery()
        .args(["rip", "--drive", "Q:", "--all"])
        .output()
        .expect("run discovery");
    assert_ne!(out.status.code(), Some(2), "{:?}", out.stderr);
}

#[test]
fn rip_help_documents_the_flac_options() {
    let out = discovery()
        .args(["rip", "--help"])
        .output()
        .expect("run discovery");
    let text = String::from_utf8_lossy(&out.stdout);
    for flag in ["--flac", "--flac-level", "--delete-pcm"] {
        assert!(text.contains(flag), "help was: {text}");
    }
    assert!(text.contains("decode it again"), "help was: {text}");
}

#[test]
fn the_flac_level_and_delete_pcm_need_the_flac_flag() {
    for extra in [vec!["--flac-level", "3"], vec!["--delete-pcm"]] {
        let mut args = vec!["rip", "--drive", "G:", "--track", "1"];
        args.extend(extra.iter().copied());
        let out = discovery().args(&args).output().expect("run discovery");
        assert_eq!(out.status.code(), Some(2), "{args:?}");
    }
}

#[test]
fn the_flac_level_is_between_zero_and_eight() {
    let out = discovery()
        .args([
            "rip",
            "--drive",
            "G:",
            "--track",
            "1",
            "--flac",
            "--flac-level",
            "9",
        ])
        .output()
        .expect("run discovery");
    assert_eq!(out.status.code(), Some(2));
    // A valid level parses; the run then fails at the drive, not at the arguments.
    let out = discovery()
        .args([
            "rip",
            "--drive",
            "Q:",
            "--track",
            "1",
            "--flac",
            "--flac-level",
            "8",
        ])
        .output()
        .expect("run discovery");
    assert_ne!(out.status.code(), Some(2), "{:?}", out.stderr);
}

fn scratch_dir(name: &str) -> std::path::PathBuf {
    let dir = std::env::temp_dir().join(format!("flacripper-cli-{}-{name}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    dir
}

#[test]
fn encode_makes_a_checked_flac_from_a_pcm_file_without_a_drive() {
    let dir = scratch_dir("encode-ok");
    let pcm: Vec<u8> = (0..2352 * 3).map(|i| (i * 7 % 251) as u8).collect();
    std::fs::write(dir.join("t.pcm"), &pcm).unwrap();
    let out = discovery()
        .args(["encode", "--pcm"])
        .arg(dir.join("t.pcm"))
        .output()
        .expect("run discovery");
    assert_eq!(out.status.code(), Some(0), "{:?}", out.stderr);
    assert!(dir.join("t.flac").exists());
    let text = String::from_utf8_lossy(&out.stdout);
    assert!(text.contains("identical to the PCM"), "{text}");
    assert!(text.contains("does not show"), "{text}");

    // A second run refuses to replace the file, with the usage exit code.
    let again = discovery()
        .args(["encode", "--pcm"])
        .arg(dir.join("t.pcm"))
        .output()
        .expect("run discovery");
    assert_eq!(again.status.code(), Some(2));
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn encode_rejects_a_bad_level_a_missing_file_and_an_odd_length() {
    let dir = scratch_dir("encode-bad");
    std::fs::write(dir.join("odd.pcm"), [0u8; 5]).unwrap();
    for args in [vec!["encode", "--pcm", "no-such-file.pcm"], vec!["encode"]] {
        let out = discovery().args(&args).output().expect("run discovery");
        assert_eq!(out.status.code(), Some(2), "{args:?}");
    }
    let out = discovery()
        .args(["encode", "--flac-level", "9", "--pcm"])
        .arg(dir.join("odd.pcm"))
        .output()
        .expect("run discovery");
    assert_eq!(out.status.code(), Some(2));
    let out = discovery()
        .args(["encode", "--pcm"])
        .arg(dir.join("odd.pcm"))
        .output()
        .expect("run discovery");
    assert_eq!(out.status.code(), Some(2));
    assert!(!dir.join("odd.flac").exists());
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn the_accuraterip_commands_are_documented_and_say_they_use_no_network() {
    let help = discovery().arg("--help").output().expect("run discovery");
    let text = String::from_utf8_lossy(&help.stdout);
    for name in ["accuraterip-ids", "checksum", "check"] {
        assert!(text.contains(name), "help was: {text}");
    }
    for sub in ["accuraterip-ids", "check"] {
        let out = discovery()
            .args([sub, "--help"])
            .output()
            .expect("run discovery");
        let text = String::from_utf8_lossy(&out.stdout);
        assert!(text.contains("no network request"), "{sub}: {text}");
    }
    let rip = discovery()
        .args(["rip", "--help"])
        .output()
        .expect("run discovery");
    assert!(String::from_utf8_lossy(&rip.stdout).contains("--accuraterip-entry"));
}

#[test]
fn checksum_prints_the_hand_computed_values_for_a_tiny_file() {
    let dir = scratch_dir("checksum");
    // Three frames with the 32-bit values 1, 2 and 3 on a middle track: 1*1 + 2*2 + 3*3 = 14.
    let mut pcm = Vec::new();
    for v in [1u32, 2, 3] {
        pcm.extend_from_slice(&v.to_le_bytes());
    }
    std::fs::write(dir.join("t.pcm"), &pcm).unwrap();
    let out = discovery()
        .args(["checksum", "--track", "2", "--of", "3", "--pcm"])
        .arg(dir.join("t.pcm"))
        .output()
        .expect("run discovery");
    assert_eq!(out.status.code(), Some(0), "{:?}", out.stderr);
    let text = String::from_utf8_lossy(&out.stdout);
    assert!(text.contains("v1 0000000e, v2 0000000e"), "{text}");
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn checksum_and_check_reject_bad_input_with_the_usage_exit_code() {
    let dir = scratch_dir("checksum-bad");
    std::fs::write(dir.join("t.pcm"), [0u8; 6]).unwrap();
    for args in [
        vec!["checksum", "--track", "4", "--of", "3", "--pcm", "x.pcm"],
        vec![
            "checksum",
            "--track",
            "1",
            "--of",
            "3",
            "--pcm",
            "no-such.pcm",
        ],
        vec!["check", "--log", "no-such.json", "--entry", "no-such.bin"],
    ] {
        let out = discovery().args(&args).output().expect("run discovery");
        assert_eq!(out.status.code(), Some(2), "{args:?}");
    }
    // A file that is not a whole number of frames is refused.
    let out = discovery()
        .args(["checksum", "--track", "1", "--of", "3", "--pcm"])
        .arg(dir.join("t.pcm"))
        .output()
        .expect("run discovery");
    assert_eq!(out.status.code(), Some(2));
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn checksum_of_a_flac_file_equals_the_checksum_of_its_pcm() {
    let dir = scratch_dir("checksum-flac");
    let pcm: Vec<u8> = (0..2352 * 3).map(|i| (i * 7 % 251) as u8).collect();
    std::fs::write(dir.join("t.pcm"), &pcm).unwrap();
    let enc = discovery()
        .args(["encode", "--pcm"])
        .arg(dir.join("t.pcm"))
        .output()
        .expect("run discovery");
    assert_eq!(enc.status.code(), Some(0), "{:?}", enc.stderr);

    let from_pcm = discovery()
        .args(["checksum", "--track", "1", "--of", "3", "--pcm"])
        .arg(dir.join("t.pcm"))
        .output()
        .expect("run discovery");
    let from_flac = discovery()
        .args(["checksum", "--track", "1", "--of", "3", "--flac"])
        .arg(dir.join("t.flac"))
        .output()
        .expect("run discovery");
    assert_eq!(from_flac.status.code(), Some(0), "{:?}", from_flac.stderr);
    assert_eq!(from_flac.stdout, from_pcm.stdout);
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn checksum_needs_exactly_one_of_pcm_and_flac_and_rejects_a_bad_flac() {
    let dir = scratch_dir("checksum-flac-bad");
    std::fs::write(dir.join("t.pcm"), [0u8; 8]).unwrap();
    std::fs::write(dir.join("bad.flac"), b"not a flac file").unwrap();
    let neither = discovery()
        .args(["checksum", "--track", "1", "--of", "3"])
        .output()
        .expect("run discovery");
    assert_eq!(neither.status.code(), Some(2));
    let both = discovery()
        .args(["checksum", "--track", "1", "--of", "3", "--pcm"])
        .arg(dir.join("t.pcm"))
        .arg("--flac")
        .arg(dir.join("bad.flac"))
        .output()
        .expect("run discovery");
    assert_eq!(both.status.code(), Some(2));
    let bad = discovery()
        .args(["checksum", "--track", "1", "--of", "3", "--flac"])
        .arg(dir.join("bad.flac"))
        .output()
        .expect("run discovery");
    assert_eq!(bad.status.code(), Some(2), "{:?}", bad.stderr);
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn checksum_also_prints_the_crc32_that_ctdb_uses() {
    let dir = scratch_dir("checksum-crc32");
    let mut pcm = Vec::new();
    for v in [1u32, 2, 3] {
        pcm.extend_from_slice(&v.to_le_bytes());
    }
    std::fs::write(dir.join("t.pcm"), &pcm).unwrap();
    let out = discovery()
        .args(["checksum", "--track", "2", "--of", "3", "--pcm"])
        .arg(dir.join("t.pcm"))
        .output()
        .expect("run discovery");
    assert_eq!(out.status.code(), Some(0), "{:?}", out.stderr);
    let text = String::from_utf8_lossy(&out.stdout);
    assert!(text.contains("crc32 b0e02293"), "{text}");
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn the_ctdb_commands_are_documented_and_say_they_use_no_network() {
    let help = discovery().arg("--help").output().expect("run discovery");
    let text = String::from_utf8_lossy(&help.stdout);
    for name in ["ctdb-id", "ctdb-check"] {
        assert!(text.contains(name), "help was: {text}");
    }
    for sub in ["ctdb-id", "ctdb-check"] {
        let out = discovery()
            .args([sub, "--help"])
            .output()
            .expect("run discovery");
        let text = String::from_utf8_lossy(&out.stdout);
        assert!(text.contains("no network request"), "{sub}: {text}");
    }
    let rip = discovery()
        .args(["rip", "--help"])
        .output()
        .expect("run discovery");
    assert!(String::from_utf8_lossy(&rip.stdout).contains("--ctdb-response"));
}

#[test]
fn ctdb_check_rejects_missing_files_and_an_old_log_with_the_usage_exit_code() {
    let dir = scratch_dir("ctdb-check-bad");
    std::fs::write(dir.join("old.rip.json"), "{\"schema_version\":\"1.2\"}").unwrap();
    std::fs::write(dir.join("r.xml"), "<ctdb></ctdb>").unwrap();
    for args in [
        vec![
            "ctdb-check",
            "--log",
            "no-such.json",
            "--response",
            "no-such.xml",
        ],
        vec!["ctdb-check"],
    ] {
        let out = discovery().args(&args).output().expect("run discovery");
        assert_eq!(out.status.code(), Some(2), "{args:?}");
    }
    let old = discovery()
        .args(["ctdb-check", "--log"])
        .arg(dir.join("old.rip.json"))
        .arg("--response")
        .arg(dir.join("r.xml"))
        .output()
        .expect("run discovery");
    assert_eq!(old.status.code(), Some(2), "{:?}", old.stderr);
    assert!(String::from_utf8_lossy(&old.stderr).contains("no ctdb block"));
    let bad_drive = discovery()
        .args(["ctdb-id", "--drive", "not-a-drive"])
        .output()
        .expect("run discovery");
    assert_eq!(bad_drive.status.code(), Some(2));
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn ctdb_crc_gives_the_disc_crc_of_flac_tracks_given_in_disc_order() {
    let dir = scratch_dir("ctdb-crc");
    let p1: Vec<u8> = (0..80_000).map(|i| (i * 7 % 251) as u8).collect();
    let p2: Vec<u8> = (0..80_000).map(|i| (i * 11 % 241) as u8).collect();
    for (name, pcm) in [("a", &p1), ("b", &p2)] {
        std::fs::write(dir.join(format!("{name}.pcm")), pcm).unwrap();
        let enc = discovery()
            .args(["encode", "--pcm"])
            .arg(dir.join(format!("{name}.pcm")))
            .output()
            .expect("run discovery");
        assert_eq!(enc.status.code(), Some(0), "{:?}", enc.stderr);
    }
    let out = discovery()
        .args(["ctdb-crc", "--flac"])
        .arg(dir.join("a.flac"))
        .arg(dir.join("b.flac"))
        .output()
        .expect("run discovery");
    assert_eq!(out.status.code(), Some(0), "{:?}", out.stderr);
    let text = String::from_utf8_lossy(&out.stdout);
    // zlib.crc32 of the two tracks joined, without the first and last 5880 frames.
    assert!(text.contains("f15ef029"), "{text}");
    assert!(text.contains("40000 frames"), "{text}");

    let bad = discovery()
        .args(["ctdb-crc", "--flac"])
        .arg(dir.join("a.pcm"))
        .output()
        .expect("run discovery");
    assert_eq!(bad.status.code(), Some(2), "{:?}", bad.stderr);
    let none = discovery().arg("ctdb-crc").output().expect("run discovery");
    assert_eq!(none.status.code(), Some(2));
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn rip_ctdb_is_documented_and_cannot_be_combined_with_a_saved_response() {
    let rip = discovery()
        .args(["rip", "--help"])
        .output()
        .expect("run discovery");
    let text = String::from_utf8_lossy(&rip.stdout);
    assert!(text.contains("--ctdb"), "{text}");
    let flat = text.split_whitespace().collect::<Vec<_>>().join(" ");
    assert!(
        flat.contains("sending only the table of contents"),
        "{flat}"
    );
    let both = discovery()
        .args([
            "rip",
            "--drive",
            "G:",
            "--track",
            "2",
            "--ctdb",
            "--ctdb-response",
            "x.xml",
        ])
        .output()
        .expect("run discovery");
    assert_eq!(both.status.code(), Some(2), "{:?}", both.stderr);
}

#[test]
fn metadata_check_shows_paths_and_tags_for_a_good_file_and_refuses_a_bad_one() {
    let dir = scratch_dir("metadata-check");
    std::fs::write(
        dir.join("good.json"),
        r#"{"title":"Album","artist":"Band","date":"1999","tracks":[{"number":1,"title":"One"},{"number":2,"title":"Two"}]}"#,
    )
    .unwrap();
    let good = discovery()
        .args(["metadata-check", "--tracks", "2", "--metadata"])
        .arg(dir.join("good.json"))
        .output()
        .expect("run discovery");
    assert_eq!(good.status.code(), Some(0), "{:?}", good.stderr);
    let text = String::from_utf8_lossy(&good.stdout);
    assert!(text.contains("01 - One.flac"), "{text}");
    assert!(text.contains("  TITLE=Two"), "{text}");

    std::fs::write(
        dir.join("bad.json"),
        r#"{"title":"Album","artist":"Band","tracks":[]}"#,
    )
    .unwrap();
    let bad = discovery()
        .args(["metadata-check", "--tracks", "2", "--metadata"])
        .arg(dir.join("bad.json"))
        .output()
        .expect("run discovery");
    assert_eq!(bad.status.code(), Some(2), "{:?}", bad.stderr);
    assert!(String::from_utf8_lossy(&bad.stderr).contains("track 1"));
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn the_metadata_commands_are_documented_and_metadata_template_never_replaces_a_file() {
    let help = discovery().arg("--help").output().expect("run discovery");
    let text = String::from_utf8_lossy(&help.stdout);
    for name in ["metadata-template", "metadata-check"] {
        assert!(text.contains(name), "help was: {text}");
    }
    for sub in ["metadata-template", "metadata-check"] {
        let out = discovery()
            .args([sub, "--help"])
            .output()
            .expect("run discovery");
        let flat = String::from_utf8_lossy(&out.stdout)
            .split_whitespace()
            .collect::<Vec<_>>()
            .join(" ");
        assert!(flat.contains("no network request"), "{sub}: {flat}");
    }
    // An existing file stops the command before the drive is touched.
    let dir = scratch_dir("metadata-template");
    std::fs::write(dir.join("album.json"), "keep me").unwrap();
    let out = discovery()
        .args(["metadata-template", "--drive", "G:", "--out"])
        .arg(dir.join("album.json"))
        .output()
        .expect("run discovery");
    assert_eq!(out.status.code(), Some(2), "{:?}", out.stderr);
    assert_eq!(
        std::fs::read_to_string(dir.join("album.json")).unwrap(),
        "keep me"
    );
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn rip_metadata_flags_are_documented_and_cannot_be_misused() {
    let rip = discovery()
        .args(["rip", "--help"])
        .output()
        .expect("run discovery");
    let flat = String::from_utf8_lossy(&rip.stdout)
        .split_whitespace()
        .collect::<Vec<_>>()
        .join(" ");
    for flag in ["--metadata", "--cd-text", "--layout"] {
        assert!(flat.contains(flag), "{flag}: {flat}");
    }
    // A file and CD-Text exclude each other.
    let both = discovery()
        .args([
            "rip",
            "--drive",
            "G:",
            "--track",
            "2",
            "--cd-text",
            "--metadata",
            "a.json",
        ])
        .output()
        .expect("run discovery");
    assert_eq!(both.status.code(), Some(2), "{:?}", both.stderr);
    // A layout means nothing without metadata, so it is refused instead of ignored.
    let layout = discovery()
        .args(["rip", "--drive", "G:", "--track", "2", "--layout", "flat"])
        .output()
        .expect("run discovery");
    assert_eq!(layout.status.code(), Some(2), "{:?}", layout.stderr);
    assert!(String::from_utf8_lossy(&layout.stderr).contains("--layout"));
    // An unknown layout is refused by the parser.
    let tree = discovery()
        .args([
            "rip",
            "--drive",
            "G:",
            "--track",
            "2",
            "--metadata",
            "a.json",
            "--layout",
            "tree",
        ])
        .output()
        .expect("run discovery");
    assert_eq!(tree.status.code(), Some(2));
}

#[test]
fn the_cue_flag_and_command_are_documented_and_the_flag_needs_all() {
    let rip = discovery()
        .args(["rip", "--help"])
        .output()
        .expect("run discovery");
    let flat = String::from_utf8_lossy(&rip.stdout)
        .split_whitespace()
        .collect::<Vec<_>>()
        .join(" ");
    assert!(flat.contains("--cue"), "{flat}");
    assert!(flat.contains("no INDEX 00, ISRC or CATALOG"), "{flat}");

    let help = discovery().arg("--help").output().expect("run discovery");
    assert!(String::from_utf8_lossy(&help.stdout).contains("cue"));
    let cue = discovery()
        .args(["cue", "--help"])
        .output()
        .expect("run discovery");
    let flat = String::from_utf8_lossy(&cue.stdout)
        .split_whitespace()
        .collect::<Vec<_>>()
        .join(" ");
    assert!(flat.contains("no network request"), "{flat}");

    // Refused by the parser, before anything touches a drive: a sheet describes the whole disc.
    let single = discovery()
        .args(["rip", "--drive", "G:", "--track", "2", "--cue"])
        .output()
        .expect("run discovery");
    assert_eq!(single.status.code(), Some(2), "{:?}", single.stderr);
    // The command needs its metadata file named.
    let missing = discovery()
        .args(["cue", "--drive", "G:"])
        .output()
        .expect("run discovery");
    assert_eq!(missing.status.code(), Some(2), "{:?}", missing.stderr);
}

#[test]
fn musicbrainz_lookup_needs_a_drive_or_a_saved_answer_and_an_output_file() {
    let out = discovery()
        .args(["musicbrainz-lookup", "--out", "album.json"])
        .output()
        .expect("run discovery");
    assert_eq!(out.status.code(), Some(2));
    let out = discovery()
        .args(["musicbrainz-lookup", "--drive", "G:"])
        .output()
        .expect("run discovery");
    assert_eq!(out.status.code(), Some(2));
}

#[test]
fn a_saved_answer_cannot_be_combined_with_a_contact_or_fuzzy() {
    for extra in [["--contact", "x https://example.org"], ["--fuzzy", ""]] {
        let mut args = vec![
            "musicbrainz-lookup",
            "--response",
            "answer.json",
            "--out",
            "album.json",
            extra[0],
        ];
        if !extra[1].is_empty() {
            args.push(extra[1]);
        }
        let out = discovery().args(args).output().expect("run discovery");
        assert_eq!(out.status.code(), Some(2));
        let err = String::from_utf8_lossy(&out.stderr);
        assert!(err.contains("cannot be used with"), "stderr was: {err}");
    }
}

#[test]
fn a_pick_below_one_is_a_usage_error() {
    let out = discovery()
        .args([
            "musicbrainz-lookup",
            "--response",
            "answer.json",
            "--out",
            "album.json",
            "--pick",
            "0",
        ])
        .output()
        .expect("run discovery");
    assert_eq!(out.status.code(), Some(2));
}

#[test]
fn a_missing_saved_answer_is_reported_without_touching_a_drive() {
    let out = discovery()
        .args([
            "musicbrainz-lookup",
            "--response",
            "this-file-does-not-exist.json",
            "--out",
            "album.json",
        ])
        .output()
        .expect("run discovery");
    assert!(!out.status.success());
    let err = String::from_utf8_lossy(&out.stderr);
    assert!(err.contains("cannot read"), "stderr was: {err}");
}

#[test]
fn musicbrainz_help_documents_the_contact_and_that_the_saved_form_uses_no_network() {
    let out = discovery()
        .args(["musicbrainz-lookup", "--help"])
        .output()
        .expect("run discovery");
    let text = String::from_utf8_lossy(&out.stdout);
    assert!(text.contains("FLACRIPPER_CONTACT"), "{text}");
    assert!(text.contains("no network"), "{text}");
}

#[test]
fn rip_cover_needs_flac_and_cover_fetch_needs_a_metadata_file_and_an_output() {
    let out = discovery()
        .args(["rip", "--drive", "G:", "--all", "--cover", "cover.jpg"])
        .output()
        .expect("run discovery");
    assert_eq!(out.status.code(), Some(2));
    let err = String::from_utf8_lossy(&out.stderr);
    assert!(err.contains("--flac"), "stderr was: {err}");
    let out = discovery()
        .args(["cover-fetch", "--out", "cover.jpg"])
        .output()
        .expect("run discovery");
    assert_eq!(out.status.code(), Some(2));
    let out = discovery()
        .args([
            "cover-fetch",
            "--metadata",
            "album.json",
            "--out",
            "c.jpg",
            "--size",
            "huge",
        ])
        .output()
        .expect("run discovery");
    assert_eq!(out.status.code(), Some(2));
}

#[test]
fn cover_check_reports_a_missing_or_unusable_file_without_touching_a_drive() {
    let out = discovery()
        .args(["cover-check", "--cover", "this-file-does-not-exist.jpg"])
        .output()
        .expect("run discovery");
    assert!(!out.status.success());
    assert!(String::from_utf8_lossy(&out.stderr).contains("cannot read the cover"));
}

#[test]
fn cover_help_documents_the_contact_and_that_check_uses_no_network() {
    let out = discovery()
        .args(["cover-fetch", "--help"])
        .output()
        .expect("run discovery");
    let text = String::from_utf8_lossy(&out.stdout);
    assert!(text.contains("FLACRIPPER_CONTACT"), "{text}");
    let out = discovery()
        .args(["cover-check", "--help"])
        .output()
        .expect("run discovery");
    assert!(String::from_utf8_lossy(&out.stdout).contains("no network"));
}

#[test]
fn subchannel_probe_needs_a_drive_and_says_it_reads_only() {
    let out = discovery()
        .args(["subchannel-probe"])
        .output()
        .expect("run discovery");
    assert_eq!(out.status.code(), Some(2));
    let out = discovery()
        .args(["subchannel-probe", "--help"])
        .output()
        .expect("run discovery");
    assert!(String::from_utf8_lossy(&out.stdout).contains("Read-only"));
}

#[test]
fn subchannel_options_need_a_drive_or_flac_and_check_reads_a_file_only() {
    let out = discovery()
        .args(["subchannel"])
        .output()
        .expect("run discovery");
    assert_eq!(out.status.code(), Some(2));
    let out = discovery()
        .args(["rip", "--drive", "G:", "--all", "--subchannel", "scan.json"])
        .output()
        .expect("run discovery");
    assert_eq!(out.status.code(), Some(2));
    assert!(String::from_utf8_lossy(&out.stderr).contains("--flac"));
    let out = discovery()
        .args([
            "subchannel-check",
            "--scan",
            "this-file-does-not-exist.json",
        ])
        .output()
        .expect("run discovery");
    assert!(!out.status.success());
    assert!(String::from_utf8_lossy(&out.stderr).contains("cannot read"));
}

#[test]
fn eta_help_says_it_is_an_estimate_and_reads_only_the_table_of_contents() {
    let out = discovery()
        .args(["eta", "--help"])
        .output()
        .expect("run discovery");
    assert!(out.status.success(), "status: {:?}", out.status);
    let text = String::from_utf8_lossy(&out.stdout).to_lowercase();
    assert!(text.contains("estimate"), "help output was: {text}");
    assert!(
        text.contains("table of contents"),
        "help output was: {text}"
    );
    assert!(text.contains("--no-scan"), "help output was: {text}");
}

#[test]
fn eta_with_an_invalid_drive_is_a_usage_error() {
    let out = discovery()
        .args(["eta", "--drive", "12"])
        .output()
        .expect("run discovery");
    assert_eq!(out.status.code(), Some(2));
    let err = String::from_utf8_lossy(&out.stderr);
    assert!(err.contains("not a drive letter"), "stderr was: {err}");
}

#[test]
fn auto_help_documents_the_release_option() {
    let out = discovery()
        .args(["auto", "--help"])
        .output()
        .expect("run discovery");
    assert!(out.status.success());
    let text = String::from_utf8_lossy(&out.stdout);
    assert!(text.contains("--release"), "help was: {text}");
    assert!(text.contains("musicbrainz.org/release"), "help was: {text}");
}

#[test]
fn a_release_address_that_is_not_one_is_refused_before_the_drive_is_touched() {
    for bad in [
        "https://example.org/release/aaaaaaaa-aaaa-4aaa-8aaa-aaaaaaaaaaaa",
        "https://musicbrainz.org/release-group/aaaaaaaa-aaaa-4aaa-8aaa-aaaaaaaaaaaa",
        "nonsense",
    ] {
        let out = discovery()
            .args(["auto", "--drive", "Z", "--online", "--release", bad])
            .output()
            .expect("run discovery");
        assert_eq!(out.status.code(), Some(2), "{bad}");
        let err = String::from_utf8_lossy(&out.stderr);
        assert!(err.contains("--release"), "{bad}: {err}");
        assert!(err.contains("Nothing was read or sent"), "{bad}: {err}");
    }
}

#[test]
fn a_release_without_online_is_refused() {
    let out = discovery()
        .args([
            "auto",
            "--drive",
            "Z",
            "--release",
            "aaaaaaaa-aaaa-4aaa-8aaa-aaaaaaaaaaaa",
        ])
        .output()
        .expect("run discovery");
    assert_eq!(out.status.code(), Some(2));
    assert!(String::from_utf8_lossy(&out.stderr).contains("--online"));
}

/// A folder with one ripped track, made by the tool's own encoder and writer.
fn ripped_disc(name: &str) -> (std::path::PathBuf, std::path::PathBuf) {
    let root = std::env::temp_dir().join(format!("cli-enhance-{}-{name}", std::process::id()));
    let _ = std::fs::remove_dir_all(&root);
    let album = root.join("Rips").join("Artist").join("Album");
    std::fs::create_dir_all(&album).unwrap();
    std::fs::write(root.join("t.pcm"), vec![9u8; 4 * 2000]).unwrap();
    let options = flac_output::EncodeOptions {
        tags: vec![("TRACKNUMBER".into(), "1".into())],
        ..Default::default()
    };
    flac_output::encode_and_verify(&root.join("t.pcm"), &album.join("01 - A.flac"), &options)
        .unwrap();
    (root, album)
}

#[test]
fn enhance_makes_a_copy_under_the_output_folder_and_refuses_to_replace_it() {
    let (root, album) = ripped_disc("copy");
    let original = std::fs::read(album.join("01 - A.flac")).unwrap();
    let run = |extra: &[&str]| {
        discovery()
            .args(["enhance", "--profile", "reference", "--album"])
            .arg(&album)
            .arg("--out")
            .arg(root.join("Rips"))
            .args(extra)
            .output()
            .expect("run discovery")
    };
    let out = run(&[]);
    let text = String::from_utf8_lossy(&out.stdout);
    assert!(out.status.success(), "{out:?}");
    assert!(text.contains("Exported 1 track(s)") && text.contains("24 bits"));
    assert!(text.contains("add no detail"), "{text}");
    let copy = root.join("Rips/Enhanced/Artist/Album [reference]/01 - A.flac");
    assert_eq!(flac_output::read_info(&copy).unwrap().bits_per_sample, 24);

    let again = run(&["--bits", "16"]);
    assert_eq!(again.status.code(), Some(2));
    assert!(String::from_utf8_lossy(&again.stderr).contains("already exists"));
    assert!(run(&["--bits", "16", "--overwrite"]).status.success());
    assert_eq!(flac_output::read_info(&copy).unwrap().bits_per_sample, 16);
    assert_eq!(
        std::fs::read(album.join("01 - A.flac")).unwrap(),
        original,
        "the original is not touched"
    );
    std::fs::remove_dir_all(&root).unwrap();
}

#[test]
fn enhance_lists_profiles_and_explains_a_wrong_one() {
    let out = discovery()
        .args(["enhance", "--list-profiles"])
        .output()
        .unwrap();
    assert!(out.status.success());
    let text = String::from_utf8_lossy(&out.stdout);
    for id in ["reference", "warm", "detail", "sound-profiles"] {
        assert!(text.contains(id), "{text}");
    }
    let out = discovery()
        .args(["enhance", "--album", ".", "--profile", "nope"])
        .output()
        .unwrap();
    assert_eq!(out.status.code(), Some(2));
    assert!(String::from_utf8_lossy(&out.stderr).contains("no sound profile"));
    let out = discovery()
        .args(["enhance", "--profile", "warm"])
        .output()
        .unwrap();
    assert_eq!(out.status.code(), Some(2), "an album is needed");
}
