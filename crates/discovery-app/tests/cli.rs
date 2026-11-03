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
}
