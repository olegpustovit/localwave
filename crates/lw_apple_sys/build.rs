fn main() {
    println!("cargo:rerun-if-changed=src/platform.m");
    println!("cargo:rerun-if-changed=src/platform.h");
    println!("cargo:rerun-if-changed=src/bookmarks.m");
    println!("cargo:rerun-if-changed=src/audio.m");
    println!("cargo:rerun-if-changed=src/scan.m");
    println!("cargo:rerun-if-changed=src/preferences.m");
    println!("cargo:rerun-if-changed=src/cloud.m");
    println!("cargo:rerun-if-changed=src/artwork.m");
    println!("cargo:rerun-if-changed=src/copy.m");
    println!("cargo:rerun-if-changed=src/http.m");
    println!("cargo:rerun-if-changed=src/keychain.m");
    println!("cargo:rerun-if-changed=src/profile.m");
    println!("cargo:rerun-if-changed=src/context.m");
    println!("cargo:rerun-if-changed=src/waveform.m");
    println!("cargo:rerun-if-changed=src/player.m");
    println!("cargo:rerun-if-changed=src/session.m");
    println!("cargo:rerun-if-changed=src/media.m");
    println!("cargo:rerun-if-changed=src/history.m");
    println!("cargo:rerun-if-changed=src/window.m");
    println!("cargo:rerun-if-changed=src/observer.m");
    let os = std::env::var("CARGO_CFG_TARGET_OS").unwrap_or_default();
    if os == "macos" || os == "ios" {
        let mut native = cc::Build::new();
        if std::env::var_os("CARGO_FEATURE_INTEROP_TEST").is_some() {
            native.define("LW_INTEROP_TEST", None);
        }
        native
            .file("src/platform.m")
            .file("src/bookmarks.m")
            .file("src/audio.m")
            .file("src/scan.m")
            .file("src/preferences.m")
            .file("src/cloud.m")
            .file("src/artwork.m")
            .file("src/copy.m")
            .file("src/http.m")
            .file("src/keychain.m")
            .file("src/profile.m")
            .file("src/context.m")
            .file("src/waveform.m")
            .file("src/player.m")
            .file("src/session.m")
            .file("src/media.m")
            .file("src/history.m")
            .file("src/window.m")
            .file("src/observer.m")
            .flag("-fobjc-arc")
            .warnings(true)
            .flag("-Werror");
        if os == "macos" {
            native.flag("-mmacosx-version-min=15.0");
        } else {
            let target = std::env::var("TARGET").unwrap_or_default();
            native.flag(if target.ends_with("-sim") {
                "-mios-simulator-version-min=18.0"
            } else {
                "-miphoneos-version-min=18.0"
            });
        }
        native.compile("lw_apple");
        println!("cargo:rustc-link-lib=framework=Foundation");
        println!("cargo:rustc-link-lib=framework=Security");
        println!(
            "cargo:rustc-link-lib=framework={}",
            if os == "ios" { "UIKit" } else { "AppKit" }
        );
        println!("cargo:rustc-link-lib=framework=AVFoundation");
        println!("cargo:rustc-link-lib=framework=MediaPlayer");
        println!("cargo:rustc-link-lib=framework=CoreMedia");
        println!("cargo:rustc-link-lib=framework=ImageIO");
        println!("cargo:rustc-link-lib=framework=CoreGraphics");
        println!("cargo:rustc-link-lib=framework=AVKit");
        if os == "macos" {
            println!("cargo:rustc-link-lib=framework=CoreServices");
        }
    }
    if os == "linux" {
        linux();
    }
}

/// The same C interface over GStreamer, GIO, libsecret, GdkPixbuf and libcurl.
fn linux() {
    const PACKAGES: [&str; 8] = [
        "gstreamer-1.0",
        "gstreamer-app-1.0",
        "gstreamer-audio-1.0",
        "gstreamer-pbutils-1.0",
        "gio-unix-2.0",
        "libsecret-1",
        "gdk-pixbuf-2.0",
        "libcurl",
    ];
    println!("cargo:rerun-if-changed=src/linux");
    println!("cargo:rerun-if-env-changed=PKG_CONFIG_PATH");
    let query = |argument: &str| {
        let output = std::process::Command::new("pkg-config")
            .arg(argument)
            .args(PACKAGES)
            .output()
            .expect("pkg-config is required on Linux");
        assert!(
            output.status.success(),
            "Install the development packages listed in README.md: {}",
            String::from_utf8_lossy(&output.stderr)
        );
        String::from_utf8(output.stdout).expect("pkg-config output must be UTF-8")
    };
    let mut native = cc::Build::new();
    if std::env::var_os("CARGO_FEATURE_INTEROP_TEST").is_some() {
        native.define("LW_INTEROP_TEST", None);
    }
    native.include("src").define("_GNU_SOURCE", None);
    for flag in query("--cflags").split_whitespace() {
        native.flag(flag);
    }
    let mut sources: Vec<_> = std::fs::read_dir("src/linux")
        .expect("src/linux")
        .map(|entry| entry.expect("src/linux entry").path())
        .filter(|path| path.extension().is_some_and(|extension| extension == "c"))
        .collect();
    sources.sort();
    native.files(sources).warnings(true).compile("lw_linux");
    for flag in query("--libs").split_whitespace() {
        if let Some(directory) = flag.strip_prefix("-L") {
            println!("cargo:rustc-link-search=native={directory}");
        } else if let Some(library) = flag.strip_prefix("-l") {
            println!("cargo:rustc-link-lib={library}");
        }
    }
}
