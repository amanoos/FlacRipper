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
