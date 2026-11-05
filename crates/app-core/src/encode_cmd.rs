//! `discovery encode`: make a FLAC file from an existing raw PCM file and prove, by decoding it
//! again, that the FLAC holds exactly that PCM. No drive and no rip log are involved.

use std::path::{Path, PathBuf};

use flac_output::{encode_and_verify, EncodeOptions, FlacError, FlacReport};

use crate::read_test::Failure;

pub struct EncodeArgs {
    pub pcm: PathBuf,
    /// Default: the PCM file's name with `.flac`.
    pub out: Option<PathBuf>,
    pub level: u8,
    pub overwrite: bool,
}

/// The file the FLAC goes to when `--out` is not given.
pub fn default_output(pcm: &Path) -> PathBuf {
    pcm.with_extension("flac")
}

fn failure(e: FlacError) -> Failure {
    match e {
        FlacError::Input(_)
        | FlacError::AlreadyExists(_)
        | FlacError::BadLevel(_)
        | FlacError::Io { .. } => Failure::Usage(e.to_string()),
        _ => Failure::Device(e.to_string()),
    }
}

pub fn render(report: &FlacReport, out: &Path) -> String {
    format!(
        "FLAC: {} ({} bytes, level {})\nDecoded again with {}: the audio is identical to the PCM \
         ({} bytes, SHA-256 {}).\nThis shows the FLAC holds exactly that PCM; it does not show the \
         PCM matches any disc.\n",
        out.display(),
        report.flac_bytes,
        report.level,
        report.decoder,
        report.source.bytes,
        report.source.sha256
    )
}

pub fn run(args: &EncodeArgs) -> Result<FlacReport, Failure> {
    let out = args
        .out
        .clone()
        .unwrap_or_else(|| default_output(&args.pcm));
    let options = EncodeOptions {
        level: args.level,
        tags: vec![(
            "ENCODER".to_string(),
            format!("discovery {}", env!("CARGO_PKG_VERSION")),
        )],
        overwrite: args.overwrite,
        picture: None,
    };
    eprintln!(
        "Encoding {} and decoding it again to check it...",
        args.pcm.display()
    );
    let report = encode_and_verify(&args.pcm, &out, &options).map_err(failure)?;
    print!("{}", render(&report, &out));
    Ok(report)
}

#[cfg(test)]
mod tests {
    use std::fs;

    use super::*;

    fn scratch(name: &str) -> PathBuf {
        let dir =
            std::env::temp_dir().join(format!("flacripper-encode-{}-{name}", std::process::id()));
        let _ = fs::remove_dir_all(&dir);
        fs::create_dir_all(&dir).unwrap();
        dir
    }

    fn pcm_bytes() -> Vec<u8> {
        (0..2352 * 4).map(|i| (i * 13 % 251) as u8).collect()
    }

    fn args(pcm: PathBuf) -> EncodeArgs {
        EncodeArgs {
            pcm,
            out: None,
            level: 5,
            overwrite: false,
        }
    }

    #[test]
    fn the_output_defaults_to_the_pcm_name_with_flac() {
        assert_eq!(
            default_output(Path::new("rips/track02.pcm")),
            PathBuf::from("rips/track02.flac")
        );
    }

    #[test]
    fn an_existing_pcm_file_is_encoded_and_checked() {
        let dir = scratch("ok");
        fs::write(dir.join("t.pcm"), pcm_bytes()).unwrap();
        let report = run(&args(dir.join("t.pcm"))).unwrap();
        assert!(dir.join("t.flac").exists());
        assert_eq!(report.source, report.decoded);
        assert!(render(&report, &dir.join("t.flac")).contains("does not show"));
        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn bad_input_is_a_usage_error_and_leaves_no_flac() {
        let dir = scratch("bad");
        fs::write(dir.join("odd.pcm"), [0u8; 7]).unwrap();
        for (pcm, why) in [("odd.pcm", "odd length"), ("missing.pcm", "missing")] {
            let err = run(&args(dir.join(pcm))).err().unwrap();
            assert!(matches!(err, Failure::Usage(_)), "{why}: {err}");
        }
        assert!(!dir.join("odd.flac").exists());
        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn an_existing_flac_is_not_replaced_without_overwrite() {
        let dir = scratch("exists");
        fs::write(dir.join("t.pcm"), pcm_bytes()).unwrap();
        fs::write(dir.join("t.flac"), b"keep me").unwrap();
        assert!(matches!(
            run(&args(dir.join("t.pcm"))).err().unwrap(),
            Failure::Usage(_)
        ));
        assert_eq!(fs::read(dir.join("t.flac")).unwrap(), b"keep me");
        let _ = fs::remove_dir_all(&dir);
    }
}
