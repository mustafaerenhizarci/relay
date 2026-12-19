//! macOS: builds the Objective-C parts. The mixer links into Relay; the
//! now-playing reader becomes a dylib that Relay hands to /usr/bin/perl.

use std::env;
use std::path::PathBuf;

fn main() {
    println!("cargo:rerun-if-changed=native");
    if env::var("CARGO_CFG_TARGET_OS").as_deref() != Ok("macos") {
        return;
    }
    let out = PathBuf::from(env::var("OUT_DIR").unwrap());

    cc::Build::new()
        .file("native/mixer.m")
        .flag("-fobjc-arc")
        .flag("-mmacosx-version-min=11.0")
        .flag("-Wno-unguarded-availability-new")
        .flag("-Wno-unguarded-availability")
        .compile("relay_mixer");
    println!("cargo:rustc-link-lib=framework=CoreAudio");
    println!("cargo:rustc-link-lib=framework=AppKit");

    let compiler = cc::Build::new()
        .flag("-mmacosx-version-min=11.0")
        .get_compiler();
    let status = compiler
        .to_command()
        .args(["-fobjc-arc", "-dynamiclib", "-O2"])
        .args([
            "-framework",
            "Foundation",
            "-framework",
            "AppKit",
            "-framework",
            "ImageIO",
        ])
        .arg("native/nowplaying.m")
        .arg("-o")
        .arg(out.join("nowplaying.dylib"))
        .status()
        .expect("run clang");
    assert!(status.success(), "building nowplaying.dylib failed");
}
