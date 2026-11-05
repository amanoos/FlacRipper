//! What happens when the window cannot start. The release build has no console, so an error
//! printed to the terminal would be invisible; instead the reason is written to a text file and
//! shown in Notepad, with what to do about the usual cause (no WebView2 runtime).

use std::path::{Path, PathBuf};

/// The usual reason a window cannot start on a machine that has everything else.
pub const WEBVIEW2_HINT: &str = "FlacRipper shows its window with the Microsoft Edge WebView2 \
Runtime. It is part of Windows 11 and of current Microsoft Edge; on a machine without it, install \
the Evergreen runtime from Microsoft and start FlacRipper again.";

/// The text shown to the person. `webview` adds the hint about the runtime.
pub fn error_text(what: &str, detail: &str, webview: bool) -> String {
    let mut text = format!("FlacRipper could not start.\r\n\r\n{what}: {detail}\r\n");
    if webview {
        text.push_str("\r\n");
        text.push_str(WEBVIEW2_HINT);
        text.push_str("\r\n");
    }
    text
}

/// Where the error text is written: under the per-user local data folder when there is one,
/// otherwise the temporary folder.
pub fn error_file_in(local_app_data: Option<PathBuf>, temp: &Path) -> PathBuf {
    match local_app_data {
        Some(base) => base.join("FlacRipper").join("error.txt"),
        None => temp.join("FlacRipper-error.txt"),
    }
}

/// Show the error and stop. Never returns.
pub fn fail(what: &str, detail: &str, webview: bool) -> ! {
    let text = error_text(what, detail, webview);
    eprintln!("{text}");
    let path = error_file_in(
        std::env::var_os("LOCALAPPDATA").map(PathBuf::from),
        &std::env::temp_dir(),
    );
    if let Some(parent) = path.parent() {
        let _ = std::fs::create_dir_all(parent);
    }
    if std::fs::write(&path, &text).is_ok() {
        let _ = std::process::Command::new("notepad").arg(&path).spawn();
    }
    std::process::exit(1);
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_text_says_what_failed_and_why() {
        let t = error_text("The window", "no display", false);
        assert!(t.contains("could not start"));
        assert!(t.contains("The window: no display"));
        assert!(!t.contains("WebView2"));
    }

    #[test]
    fn a_web_view_failure_says_what_to_install() {
        let t = error_text("The web view", "runtime not found", true);
        assert!(t.contains("runtime not found"));
        assert!(t.contains("WebView2 Runtime"));
        assert!(t.contains("Evergreen"));
    }

    #[test]
    fn the_file_goes_under_local_app_data_or_the_temp_folder() {
        let temp = Path::new("T:\\temp");
        let p = error_file_in(Some(PathBuf::from("C:\\Users\\me\\AppData\\Local")), temp);
        assert!(p.ends_with("FlacRipper\\error.txt") || p.ends_with("FlacRipper/error.txt"));
        assert!(p.starts_with("C:\\Users\\me\\AppData\\Local"));
        let p = error_file_in(None, temp);
        assert!(p.starts_with(temp));
        assert!(p.to_string_lossy().contains("FlacRipper-error.txt"));
    }

    #[test]
    fn the_text_is_plain_notepad_text() {
        let t = error_text("x", "y", true);
        assert!(!t.contains('\u{0}'));
        assert!(t.contains("\r\n"));
    }
}
