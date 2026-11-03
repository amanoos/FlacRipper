//! Records which compiler and source revision built the tool, so a report can be traced back to
//! the exact build that produced it.

use std::process::Command;

fn output_of(program: &str, args: &[&str]) -> String {
    Command::new(program)
        .args(args)
        .output()
        .ok()
        .filter(|o| o.status.success())
        .map(|o| String::from_utf8_lossy(&o.stdout).trim().to_string())
        .unwrap_or_default()
}

fn main() {
    let rustc = std::env::var("RUSTC").unwrap_or_else(|_| "rustc".to_string());
    let rustc_version = output_of(&rustc, &["--version"]);
    let commit = output_of("git", &["rev-parse", "--short", "HEAD"]);
    let dirty = !output_of("git", &["status", "--porcelain", "--untracked-files=no"]).is_empty();
    let commit = if commit.is_empty() {
        commit
    } else if dirty {
        format!("{commit}-dirty")
    } else {
        commit
    };

    println!("cargo:rustc-env=DISCOVERY_RUSTC_VERSION={rustc_version}");
    println!("cargo:rustc-env=DISCOVERY_GIT_COMMIT={commit}");
    println!(
        "cargo:rustc-env=DISCOVERY_TARGET={}",
        std::env::var("TARGET").unwrap_or_default()
    );
    // A commit changes the log; the working tree is re-checked whenever sources change.
    println!("cargo:rerun-if-changed=../../.git/logs/HEAD");
    println!("cargo:rerun-if-changed=src");
}
