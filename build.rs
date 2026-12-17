fn main() {
    println!("cargo:rerun-if-changed=src/midi_mac.c");
    println!("cargo:rerun-if-changed=src/movie_mac.m");
    if std::env::var("CARGO_CFG_TARGET_OS").as_deref() == Ok("macos") {
        let out = std::path::PathBuf::from(std::env::var_os("OUT_DIR").unwrap());
        let arch = if std::env::var("CARGO_CFG_TARGET_ARCH").as_deref() == Ok("aarch64") {
            "arm64"
        } else {
            "x86_64"
        };
        let object = out.join("midi_mac.o");
        let compiled = std::process::Command::new("xcrun")
            .args([
                "clang",
                "-arch",
                arch,
                "-O2",
                "-Wno-deprecated-declarations",
                "-c",
                "src/midi_mac.c",
                "-o",
            ])
            .arg(&object)
            .status()
            .expect("macOS C compiler");
        assert!(compiled.success(), "Could not compile the CoreMIDI adapter");
        let movie = out.join("movie_mac.o");
        assert!(std::process::Command::new("xcrun")
            .args([
                "clang",
                "-arch",
                arch,
                "-O2",
                "-fobjc-arc",
                "-Wno-deprecated-declarations",
                "-c",
                "src/movie_mac.m",
                "-o"
            ])
            .arg(&movie)
            .status()
            .expect("macOS Objective-C compiler")
            .success());
        for framework in [
            "AppKit",
            "OpenGL",
            "AVFoundation",
            "CoreMedia",
            "CoreVideo",
            "IOSurface",
            "CoreGraphics",
            "ImageIO",
            "Foundation",
        ] {
            println!("cargo:rustc-link-lib=framework={framework}");
        }
        let library = out.join("liblumora_midi.a");
        let archived = std::process::Command::new("xcrun")
            .args(["ar", "rcs"])
            .arg(&library)
            .arg(object)
            .arg(movie)
            .status()
            .expect("macOS archiver");
        assert!(archived.success(), "Could not archive the CoreMIDI adapter");
        println!("cargo:rustc-link-search=native={}", out.display());
        println!("cargo:rustc-link-lib=static=lumora_midi");
        println!("cargo:rustc-link-lib=framework=CoreMIDI");
        println!("cargo:rustc-link-lib=framework=CoreFoundation");
        println!("cargo:rustc-link-lib=framework=IOKit");
        println!("cargo:rustc-link-lib=framework=AudioToolbox");
        println!("cargo:rustc-link-lib=framework=CoreAudio");
    }
}
