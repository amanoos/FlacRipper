//! Small ripped discs made in code, in folders that go away with the test.
#![allow(dead_code)] // each test program uses its own part

use std::collections::BTreeMap;
use std::fs;
use std::path::{Path, PathBuf};

use enhance::{built_in_profiles, export, EnhanceError, Export, ExportRequest, Hooks, Profile};
use flac_output::{
    read_samples, BitDepth, FlacError, FlacWriter, Picture, PictureType, WriteOptions,
};
use sha2::{Digest, Sha256};

pub struct Scratch(pub PathBuf);

impl Scratch {
    pub fn new(name: &str) -> Self {
        let dir = std::env::temp_dir().join(format!("enh-{}-{name}", std::process::id()));
        let _ = fs::remove_dir_all(&dir);
        fs::create_dir_all(&dir).unwrap();
        Scratch(dir)
    }
    pub fn album(&self) -> PathBuf {
        self.0.join("Rips").join("Artist").join("1999 - Album")
    }
    pub fn dest(&self) -> PathBuf {
        self.0.join("Out").join("Album [x]")
    }
}

impl Drop for Scratch {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}

pub fn noise(frames: usize, seed: u32) -> Vec<i32> {
    let mut x = seed;
    (0..frames * 2)
        .map(|_| {
            x ^= x << 13;
            x ^= x >> 17;
            x ^= x << 5;
            (x as i32) >> 16
        })
        .collect()
}

pub fn picture() -> Picture {
    Picture {
        picture_type: PictureType::FrontCover,
        media_type: "image/jpeg".into(),
        description: "front".into(),
        width: 1,
        height: 1,
        color_depth: 24,
        colors_used: None,
        data: b"not really a jpeg".to_vec(),
    }
}

pub fn write_flac(path: &Path, bits: BitDepth, samples: &[i32], comments: &[&str]) {
    let options = WriteOptions {
        comments: comments.iter().map(|c| c.to_string()).collect(),
        pictures: vec![picture()],
        ..WriteOptions::default()
    };
    let mut w = FlacWriter::create(path, bits, samples.len() as u64 / 2, &options).unwrap();
    w.write(samples).unwrap();
    w.finish().unwrap();
}

pub fn write_track(dir: &Path, number: u32, samples: &[i32]) {
    fs::create_dir_all(dir).unwrap();
    write_flac(
        &dir.join(format!("{number:02} - Title.flac")),
        BitDepth::Sixteen,
        samples,
        &[
            "ALBUM=Album",
            &format!("TRACKNUMBER={number}"),
            "ARTIST=One",
            "ARTIST=Two",
            "MY_FIELD=kept",
            "replaygain_track_gain=-7.5 dB",
            "ENCODER=discovery 0.1.0",
            "COMMENT=Secure read, rip status secure",
        ],
    );
}

/// Three short tracks of noise with a cover, a CUE sheet and a rip log.
pub fn make_album(dir: &Path) {
    for n in 1..=3 {
        write_track(dir, n, &noise(9_000 + n as usize, n + 7));
    }
    fs::write(dir.join("cover-abc.jpg"), b"cover").unwrap();
    fs::write(dir.join("Album.cue"), b"sheet").unwrap();
    fs::write(dir.join("track01.rip.json"), b"{}").unwrap();
}

/// Every file under `dir` with the hash of its bytes.
pub fn snapshot(dir: &Path) -> BTreeMap<PathBuf, String> {
    let mut all = BTreeMap::new();
    for entry in fs::read_dir(dir).into_iter().flatten() {
        let path = entry.unwrap().path();
        if path.is_dir() {
            all.insert(path.clone(), "folder".into());
            all.extend(snapshot(&path));
        } else {
            all.insert(path.clone(), sha(&fs::read(&path).unwrap()));
        }
    }
    all
}

pub fn sha(bytes: &[u8]) -> String {
    Sha256::digest(bytes)
        .iter()
        .map(|b| format!("{b:02x}"))
        .collect()
}

pub fn samples_of(flac: &Path) -> Vec<i32> {
    let mut out = Vec::new();
    read_samples(flac, |b| {
        out.extend_from_slice(b);
        Ok::<(), FlacError>(())
    })
    .unwrap();
    out
}

pub fn profile(id: &str) -> Profile {
    built_in_profiles()
        .into_iter()
        .find(|p| p.id == id)
        .unwrap()
}

pub fn request(album: &Path, dest: &Path, bits: BitDepth) -> ExportRequest {
    ExportRequest {
        album: album.to_path_buf(),
        destination: dest.to_path_buf(),
        profile: profile("reference"),
        bits,
        overwrite: false,
        tool: "test 1.0".into(),
    }
}

pub fn run(request: &ExportRequest) -> Result<Export, EnhanceError> {
    export(
        request,
        &Hooks {
            progress: &|_| {},
            stop: &|| false,
        },
    )
}
