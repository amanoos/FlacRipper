//! Gathers the built page (`frontend/dist`) into the build's output folder so the executable can
//! carry it. If the page has not been built yet, a small stand-in page that says so is used, so
//! `cargo build --workspace` works without Node; the real page needs
//! `npm --prefix frontend run build` first.

use std::fs;
use std::path::PathBuf;

const FILES: [&str; 3] = ["index.html", "app.js", "styles.css"];

const STAND_IN_HTML: &str = "<!doctype html><meta charset=\"utf-8\"><title>FlacRipper</title>\
<p>The page was not built. Run <code>npm --prefix frontend run build</code> and build again.</p>";

fn main() {
    let out = PathBuf::from(std::env::var("OUT_DIR").expect("cargo sets OUT_DIR")).join("assets");
    fs::create_dir_all(&out).expect("create the assets folder");
    let dist = PathBuf::from("../frontend/dist");
    let built = FILES.iter().all(|f| dist.join(f).is_file());
    for f in FILES {
        let target = out.join(f);
        if built {
            fs::copy(dist.join(f), &target).expect("copy a built page file");
        } else {
            let stand_in = if f == "index.html" { STAND_IN_HTML } else { "" };
            fs::write(&target, stand_in).expect("write a stand-in page file");
        }
    }
    if !built {
        println!("cargo:warning=frontend/dist is missing: the app will show a stand-in page");
    }
    println!("cargo:rerun-if-changed=../frontend/dist");
    println!("cargo:rerun-if-changed=build.rs");
}
