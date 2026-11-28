fn main() {
    println!("cargo:rerun-if-changed=src/midi_mac.c");
    if std::env::var("CARGO_CFG_TARGET_OS").as_deref() == Ok("macos") {
        let out = std::path::PathBuf::from(std::env::var_os("OUT_DIR").unwrap());
        let arch = if std::env::var("CARGO_CFG_TARGET_ARCH").as_deref() == Ok("aarch64") { "arm64" } else { "x86_64" };
        let object = out.join("midi_mac.o");
        let compiled = std::process::Command::new("xcrun").args(["clang", "-arch", arch, "-O2", "-Wno-deprecated-declarations", "-c", "src/midi_mac.c", "-o"]).arg(&object).status().expect("macOS C compiler");
        assert!(compiled.success(), "Could not compile the CoreMIDI adapter");
        let library = out.join("libcueframe_midi.a");
        let archived = std::process::Command::new("xcrun").args(["ar", "rcs"]).arg(&library).arg(object).status().expect("macOS archiver");
        assert!(archived.success(), "Could not archive the CoreMIDI adapter");
        println!("cargo:rustc-link-search=native={}", out.display());
        println!("cargo:rustc-link-lib=static=cueframe_midi");
        println!("cargo:rustc-link-lib=framework=CoreMIDI");
        println!("cargo:rustc-link-lib=framework=CoreFoundation");
    }
}
