//! Builds eSpeak NG (vendor/espeak-ng, a git submodule) as a static library with CMake, compiles
//! its English voice data with its own tool, and writes `espeak_data.rs`, which embeds that data
//! so the plugin stays a single file.

use std::path::{Path, PathBuf};
use std::process::Command;

/// The data files the British English voice needs, relative to espeak-ng-data.
const DATA_FILES: &[&str] = &["phontab", "phonindex", "phondata", "intonations", "en_dict", "lang/gmw/en"];

fn run(cmd: &mut Command) {
    let status = cmd.status().unwrap_or_else(|e| panic!("could not run {cmd:?}: {e}"));
    assert!(status.success(), "{cmd:?} failed with {status}");
}

/// First file called `name` under `dir`.
fn find(dir: &Path, name: &str) -> Option<PathBuf> {
    for entry in std::fs::read_dir(dir).ok()?.flatten() {
        let p = entry.path();
        if p.is_dir() {
            if let Some(f) = find(&p, name) {
                return Some(f);
            }
        } else if p.file_name().is_some_and(|n| n == name) {
            return Some(p);
        }
    }
    None
}

fn main() {
    let manifest = PathBuf::from(std::env::var("CARGO_MANIFEST_DIR").unwrap());
    // Not canonicalize(): on Windows that gives a \\?\ path, which MSVC can't open.
    let src = manifest.parent().unwrap().parent().unwrap().join("vendor").join("espeak-ng");
    if !src.join("CMakeLists.txt").exists() {
        panic!("eSpeak NG source is missing: run `git submodule update --init`");
    }
    for p in ["CMakeLists.txt", "cmake", "src", "phsource", "dictsource/en_list", "dictsource/en_rules", "dictsource/en_emoji", "espeak-ng-data/lang/gmw/en"] {
        println!("cargo:rerun-if-changed={}", src.join(p).display());
    }
    println!("cargo:rerun-if-changed=build.rs");

    let out = PathBuf::from(std::env::var("OUT_DIR").unwrap());
    let build = out.join("espeak-build");

    // Static library only. sonic is off because its CMake would download it, and audio output,
    // MBROLA, async and speechPlayer aren't needed for synthesising into a buffer.
    run(Command::new("cmake").arg("-S").arg(&src).arg("-B").arg(&build).args([
        "-DBUILD_SHARED_LIBS=OFF",
        "-DUSE_LIBSONIC=OFF",
        "-DSONIC_LIB=none",
        "-DSONIC_INC=none",
        "-DUSE_LIBPCAUDIO=OFF",
        "-DUSE_MBROLA=OFF",
        "-DUSE_ASYNC=OFF",
        "-DUSE_SPEECHPLAYER=OFF",
        "-DBUILD_TESTING=OFF",
        "-DFETCHCONTENT_FULLY_DISCONNECTED=ON",
        "-DCMAKE_BUILD_TYPE=Release",
    ]));
    // Always the Release configuration: a Debug build would use MSVC's debug C runtime, which
    // doesn't link into Rust binaries.
    run(Command::new("cmake").arg("--build").arg(&build).args(["--config", "Release", "--target", "espeak-ng-bin", "--parallel"]));

    let lib_name = if cfg!(target_env = "msvc") { ["espeak-ng.lib", "ucd.lib"] } else { ["libespeak-ng.a", "libucd.a"] };
    for (file, link) in lib_name.iter().zip(["espeak-ng", "ucd"]) {
        // The tool's import library is also called espeak-ng.lib; take the one in libespeak-ng.
        let dir = if link == "espeak-ng" { build.join("src/libespeak-ng") } else { build.join("src/ucd-tools") };
        let lib = find(&dir, file).unwrap_or_else(|| panic!("{file} not found under {}", dir.display()));
        println!("cargo:rustc-link-search=native={}", lib.parent().unwrap().display());
        println!("cargo:rustc-link-lib=static={link}");
    }
    if cfg!(windows) {
        // eSpeak NG looks for a data path in the registry.
        println!("cargo:rustc-link-lib=advapi32");
    }

    // Compile the data as eSpeak's own CMake rules do, English only.
    let exe = find(&build.join("src"), if cfg!(windows) { "espeak-ng.exe" } else { "espeak-ng" }).expect("espeak-ng tool not built");
    let tool = |dir: &Path, arg: &str| {
        run(Command::new(&exe).arg(arg).current_dir(dir).env("ESPEAK_DATA_PATH", &build));
    };
    tool(&src.join("phsource"), "--compile-intonations");
    tool(&src.join("phsource"), "--compile-phonemes");
    let dict_tmp = build.join("dictsource");
    std::fs::create_dir_all(&dict_tmp).unwrap();
    for f in ["en_list", "en_rules", "en_emoji"] {
        std::fs::copy(src.join("dictsource").join(f), dict_tmp.join(f)).unwrap();
    }
    tool(&dict_tmp, "--compile=en");

    // Embed the files, with a hash so a changed build unpacks to a new folder.
    let data = build.join("espeak-ng-data");
    let mut hash: u64 = 0xcbf29ce484222325;
    let mut rs = String::from("/// eSpeak NG data files: path under espeak-ng-data, contents.\npub const FILES: &[(&str, &[u8])] = &[\n");
    for f in DATA_FILES {
        let path = data.join(f);
        let bytes = std::fs::read(&path).unwrap_or_else(|e| panic!("{}: {e}", path.display()));
        for b in f.bytes().chain(bytes) {
            hash = (hash ^ b as u64).wrapping_mul(0x100000001b3);
        }
        rs.push_str(&format!("    ({f:?}, include_bytes!({:?})),\n", path.display().to_string()));
    }
    rs.push_str(&format!("];\n/// FNV-1a of the names and contents above.\npub const HASH: u64 = {hash:#x};\n"));
    std::fs::write(out.join("espeak_data.rs"), rs).unwrap();
}
