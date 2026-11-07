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

/// Where the error text is written: `error.txt` beside the program, so a portable folder keeps
/// everything it makes; the temporary folder when that folder cannot be written to.
pub fn error_file_in(app_dir: &Path, app_dir_writable: bool, temp: &Path) -> PathBuf {
    if app_dir_writable {
        app_core::portable::error_path_in(app_dir)
    } else {
        temp.join("FlacRipper-error.txt")
    }
}

/// Show the error and stop. Never returns.
pub fn fail(what: &str, detail: &str, webview: bool) -> ! {
    let text = error_text(what, detail, webview);
    eprintln!("{text}");
    let dir = app_core::portable::app_dir();
    let beside = error_file_in(&dir, true, &std::env::temp_dir());
    let path = if std::fs::write(&beside, &text).is_ok() {
        beside
    } else {
        let fallback = error_file_in(&dir, false, &std::env::temp_dir());
        if std::fs::write(&fallback, &text).is_err() {
            std::process::exit(1);
        }
        fallback
    };
    let _ = std::process::Command::new("notepad").arg(&path).spawn();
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
    fn the_file_goes_beside_the_program_or_to_the_temp_folder_when_that_cannot_be_written() {
        let temp = Path::new("T:\\temp");
        let app = Path::new("E:\\Portable\\FlacRipper");
        let p = error_file_in(app, true, temp);
        assert_eq!(p.parent(), Some(app));
        assert_eq!(p.file_name().unwrap(), "error.txt");
        let p = error_file_in(app, false, temp);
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
