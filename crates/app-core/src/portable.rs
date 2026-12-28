//! Where the program keeps its own files. It is portable: everything lives in the folder the
//! program was started from (the folder that holds the executable), so the unzipped folder can be
//! put anywhere, copied or deleted as a whole, and nothing is written to the user's profile or the
//! registry. Nothing has to be passed on the command line.
//!
//! The folder of the executable is used, not the process's current directory: a shortcut or a
//! double-click can start a program with any current directory, and the files must not wander.

use std::path::{Path, PathBuf};

pub const SETTINGS_FILE: &str = "settings.json";
pub const HISTORY_FILE: &str = "history.json";
pub const ERROR_FILE: &str = "error.txt";
/// The profile of the optical drives, built the first time the program runs.
pub const DRIVES_FILE: &str = "drives.json";
/// The web view's cache and profile, kept beside the program instead of in the user's profile.
pub const WEB_VIEW_DATA_DIR: &str = "WebView2Data";
/// The default output folder, beside the program.
pub const RIPS_DIR: &str = "Rips";
/// The person's own sound profiles for the export. Never made by the program.
pub const SOUND_PROFILES_DIR: &str = "sound-profiles";

/// The folder holding `exe`; the current folder (`.`) when that cannot be told.
pub fn app_dir_of(exe: Option<&Path>) -> PathBuf {
    exe.and_then(Path::parent)
        .filter(|p| !p.as_os_str().is_empty())
        .map(Path::to_path_buf)
        .unwrap_or_else(|| PathBuf::from("."))
}

/// The folder the running program lives in.
pub fn app_dir() -> PathBuf {
    app_dir_of(std::env::current_exe().ok().as_deref())
}

pub fn settings_path_in(dir: &Path) -> PathBuf {
    dir.join(SETTINGS_FILE)
}

pub fn history_path_in(dir: &Path) -> PathBuf {
    dir.join(HISTORY_FILE)
}

pub fn drives_path_in(dir: &Path) -> PathBuf {
    dir.join(DRIVES_FILE)
}

pub fn error_path_in(dir: &Path) -> PathBuf {
    dir.join(ERROR_FILE)
}

pub fn web_view_data_in(dir: &Path) -> PathBuf {
    dir.join(WEB_VIEW_DATA_DIR)
}

pub fn sound_profiles_in(dir: &Path) -> PathBuf {
    dir.join(SOUND_PROFILES_DIR)
}

pub fn rips_dir_in(dir: &Path) -> PathBuf {
    dir.join(RIPS_DIR)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_folder_is_the_one_holding_the_executable() {
        let exe = Path::new("D:\\Tools\\FlacRipper\\flacripper.exe");
        assert_eq!(app_dir_of(Some(exe)), Path::new("D:\\Tools\\FlacRipper"));
    }

    #[test]
    fn without_a_usable_executable_path_it_is_the_current_folder() {
        assert_eq!(app_dir_of(None), Path::new("."));
        assert_eq!(
            app_dir_of(Some(Path::new("flacripper.exe"))),
            Path::new(".")
        );
    }

    #[test]
    fn every_file_name_sits_directly_in_that_folder() {
        let d = Path::new("E:\\Portable\\FlacRipper");
        for (p, name) in [
            (settings_path_in(d), "settings.json"),
            (history_path_in(d), "history.json"),
            (error_path_in(d), "error.txt"),
            (web_view_data_in(d), "WebView2Data"),
            (rips_dir_in(d), "Rips"),
            (sound_profiles_in(d), "sound-profiles"),
        ] {
            assert_eq!(p.parent(), Some(d), "{p:?}");
            assert_eq!(p.file_name().unwrap(), name);
        }
    }

    #[test]
    fn the_running_program_reports_a_real_folder() {
        let d = app_dir();
        assert!(d.is_dir(), "{d:?}");
    }

    #[test]
    fn moving_the_folder_moves_every_path_with_it() {
        let a = Path::new("C:\\One");
        let b = Path::new("F:\\Another\\Place");
        assert_eq!(
            settings_path_in(a).file_name(),
            settings_path_in(b).file_name()
        );
        assert!(settings_path_in(b).starts_with(b));
        assert!(!settings_path_in(b).starts_with(a));
    }
}
