//! `discovery enhance`, and the same export for the window: a processed copy of a ripped disc,
//! made with a sound profile. Reads and writes files only; no drive and no network.

use std::path::{Path, PathBuf};

use enhance::{
    destination, export, list_profiles, EnhanceError, Export, ExportRequest, Hooks, ListedProfile,
    Profile, Progress, Stage,
};
use flac_output::BitDepth;
use mmc_transport::CancelToken;

use crate::portable;
use crate::read_test::Failure;
use crate::settings::SettingsStore;

pub struct EnhanceArgs {
    /// The disc's folder of ripped FLAC files.
    pub album: PathBuf,
    /// The id of a sound profile.
    pub profile: String,
    pub bits: BitDepth,
    /// The output folder that gets `Enhanced\`; without it, the one in the saved settings.
    pub out: Option<PathBuf>,
    pub overwrite: bool,
}

/// Where the person's own sound profiles are.
pub fn profiles_dir() -> PathBuf {
    portable::sound_profiles_in(&portable::app_dir())
}

pub fn failure(e: EnhanceError) -> Failure {
    let text = e.to_string();
    match e {
        EnhanceError::Refused(_) => Failure::Usage(text),
        EnhanceError::Cancelled => Failure::Cancelled(text),
        _ => Failure::Device(text),
    }
}

/// The usable profile with this id, or why there is none.
pub fn find_profile(id: &str, dir: &Path) -> Result<Profile, String> {
    let list = list_profiles(dir);
    if let Some(p) = list
        .iter()
        .filter_map(|l| l.profile.as_ref().ok())
        .find(|p| p.id == id)
    {
        return Ok(p.clone());
    }
    let known: Vec<&str> = list
        .iter()
        .filter_map(|l| l.profile.as_ref().ok())
        .map(|p| p.id.as_str())
        .collect();
    let broken = list.iter().filter(|l| l.profile.is_err()).count();
    let hint = if broken > 0 {
        format!(
            " ({broken} file(s) in {} cannot be used; --list-profiles says why)",
            dir.display()
        )
    } else {
        String::new()
    };
    Err(format!(
        "there is no sound profile \"{id}\"; there are: {}{hint}",
        known.join(", ")
    ))
}

pub fn request(
    album: &Path,
    output_folder: &Path,
    profile: Profile,
    bits: BitDepth,
    overwrite: bool,
) -> ExportRequest {
    ExportRequest {
        album: album.to_path_buf(),
        destination: destination(output_folder, album, &profile.id),
        profile,
        bits,
        overwrite,
        tool: format!("discovery {}", env!("CARGO_PKG_VERSION")),
    }
}

/// What the export did, in words.
pub fn render(done: &Export) -> String {
    let m = &done.manifest;
    let mut text = format!(
        "Exported {} track(s) with the sound profile {} at {} bits, 44100 Hz:\n  {}\n",
        m.tracks.len(),
        m.profile.name,
        m.output_bits,
        done.folder.display()
    );
    for line in notes(done) {
        text.push_str(&line);
        text.push('\n');
    }
    text.push_str(
        "Each file was decoded again and holds exactly the audio that was made. The originals \
         were not changed.\n",
    );
    text
}

/// The things worth knowing about a finished export, one sentence each. Used by the command line
/// and the window alike.
pub fn notes(done: &Export) -> Vec<String> {
    let m = &done.manifest;
    let mut lines = Vec::new();
    if !m.processed {
        lines.push("The profile changes nothing: the audio is the same as the original's.".into());
    }
    if m.headroom_gain_db < 0.0 {
        lines.push(format!(
            "The processed audio peaked at {:+.1} dBFS, so every track was lowered by {:.1} dB to \
             keep it from clipping.",
            m.peak_dbfs.unwrap_or_default(),
            -m.headroom_gain_db
        ));
    }
    if m.clipped_samples > 0 {
        lines.push(format!(
            "{} sample(s) went past full scale and were held there.",
            m.clipped_samples
        ));
    }
    if m.output_bits > 16 {
        lines.push(
            "24 bits keep the precision of the processing; they add no detail that was not on \
             the CD."
                .into(),
        );
    }
    if !m.missing_tracks.is_empty() {
        let numbers: Vec<String> = m.missing_tracks.iter().map(u32::to_string).collect();
        lines.push(format!(
            "The folder has no track {}; the tracks on either side were not treated as joined.",
            numbers.join(", ")
        ));
    }
    if let Some(note) = &done.note {
        lines.push(format!("Note: {note}."));
    }
    lines
}

pub fn render_profiles(list: &[ListedProfile], dir: &Path) -> String {
    let mut text = String::from("Sound profiles:\n");
    for entry in list {
        let from = match &entry.file {
            None => "built in".to_string(),
            Some(file) => file.clone(),
        };
        match &entry.profile {
            Ok(p) => text.push_str(&format!("  {}  {} ({from})\n", p.id, p.name)),
            Err(e) => text.push_str(&format!("  cannot be used: {from}: {e}\n")),
        }
    }
    text.push_str(&format!(
        "Your own go in {} as .json files.\n",
        dir.display()
    ));
    text
}

pub fn run_list() -> String {
    let dir = profiles_dir();
    render_profiles(&list_profiles(&dir), &dir)
}

/// The command: one line per track and pass on standard error, Ctrl-C stops it cleanly.
pub fn run(args: &EnhanceArgs) -> Result<String, Failure> {
    let profile = find_profile(&args.profile, &profiles_dir()).map_err(Failure::Usage)?;
    let output_folder = match &args.out {
        Some(out) => out.clone(),
        None => SettingsStore::standard()
            .load()
            .map(|s| PathBuf::from(s.out_dir))
            .map_err(Failure::Usage)?,
    };
    let request = request(
        &args.album,
        &output_folder,
        profile,
        args.bits,
        args.overwrite,
    );
    let cancel = CancelToken::new();
    if let Err(e) = mmc_transport::cancel_on_ctrl_c(&cancel) {
        eprintln!("warning: Ctrl-C will not stop the export cleanly: {e}");
    }
    let last = std::cell::Cell::new(None);
    let progress = |p: Progress| {
        if last.replace(Some((p.stage, p.track))) != Some((p.stage, p.track)) {
            let doing = match p.stage {
                Stage::Measuring => "Reading and measuring",
                Stage::Writing => "Writing and checking",
            };
            eprintln!("{doing} track {}...", p.track);
        }
    };
    let done = export(
        &request,
        &Hooks {
            progress: &progress,
            stop: &|| cancel.is_cancelled(),
        },
    )
    .map_err(failure)?;
    Ok(render(&done))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_export_uses_the_rippers_path_limit() {
        assert_eq!(enhance::MAX_PATH_CHARS, metadata::MAX_PATH_CHARS);
    }

    #[test]
    fn an_unknown_profile_is_answered_with_the_known_ones() {
        let none = Path::new("no such folder");
        assert_eq!(find_profile("warm", none).unwrap().name, "Warm");
        let e = find_profile("loud", none).unwrap_err();
        assert!(
            e.contains("loud") && e.contains("reference, warm, detail"),
            "{e}"
        );
    }

    #[test]
    fn a_broken_profile_is_listed_with_its_reason() {
        let dir = std::env::temp_dir().join(format!("app-sound-profiles-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        std::fs::write(dir.join("mine.json"), "{}").unwrap();
        let text = render_profiles(&list_profiles(&dir), &dir);
        let missing = find_profile("mine", &dir).unwrap_err();
        std::fs::remove_dir_all(&dir).unwrap();
        assert!(text.contains("warm  Warm (built in)"), "{text}");
        assert!(
            text.contains("cannot be used: mine.json: schema_version"),
            "{text}"
        );
        assert!(missing.contains("1 file(s)"), "{missing}");
    }
}
