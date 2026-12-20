use std::path::{Path, PathBuf};

fn find_rc_exe() -> Option<PathBuf> {
    if let Ok(path) = std::env::var("PATH") {
        for dir in std::env::split_paths(&path) {
            let candidate = dir.join("rc.exe");
            if candidate.is_file() {
                return Some(candidate);
            }
        }
    }
    let kits = Path::new(r"C:\Program Files (x86)\Windows Kits\10\bin");
    let mut versions: Vec<PathBuf> = std::fs::read_dir(kits)
        .ok()?
        .filter_map(|e| e.ok().map(|e| e.path()))
        .filter(|p| p.is_dir())
        .collect();
    versions.sort();
    versions.reverse();
    let preferred_arch = match std::env::var("CARGO_CFG_TARGET_ARCH").as_deref() {
        Ok("aarch64") => "arm64",
        Ok("x86") => "x86",
        _ => "x64",
    };
    for v in versions {
        for arch in [preferred_arch, "x64", "x86"] {
            let candidate = v.join(arch).join("rc.exe");
            if candidate.is_file() {
                return Some(candidate);
            }
        }
    }
    None
}

fn embed_windows_icon() {
    let manifest_dir = PathBuf::from(std::env::var("CARGO_MANIFEST_DIR").unwrap());
    let icon_path = manifest_dir.join("icons").join("icon.ico");
    println!("cargo:rerun-if-changed={}", icon_path.display());
    if !icon_path.is_file() {
        return;
    }
    let Some(rc_exe) = find_rc_exe() else {
        println!("cargo:warning=rc.exe not found; skipping executable icon embedding");
        return;
    };
    let out_dir = PathBuf::from(std::env::var("OUT_DIR").unwrap());
    let rc_file = out_dir.join("runecall.rc");
    let res_file = out_dir.join("runecall.res");
    let icon_escaped = icon_path.to_string_lossy().replace('\\', "\\\\");
    std::fs::write(&rc_file, format!("1 ICON \"{icon_escaped}\"\n")).expect("write runecall.rc");
    let status = std::process::Command::new(rc_exe)
        .args(["/nologo", "/fo"])
        .arg(&res_file)
        .arg(&rc_file)
        .status()
        .expect("run rc.exe");
    assert!(status.success(), "rc.exe failed with status {status}");
    println!("cargo:rustc-link-arg-bins={}", res_file.display());
}

fn stamp_changelog_version(source: &str, version: &str) -> String {
    let mut replaced = false;
    let mut out = String::with_capacity(source.len() + version.len());
    for line in source.split_inclusive('\n') {
        let bare = line.trim_end_matches(['\r', '\n']);
        let ending = &line[bare.len()..];
        if !replaced && bare == "## Unreleased" {
            out.push_str("## ");
            out.push_str(version);
            out.push_str(ending);
            replaced = true;
        } else {
            out.push_str(line);
        }
    }
    out
}

fn embed_patch_notes() {
    let manifest_dir = PathBuf::from(std::env::var("CARGO_MANIFEST_DIR").unwrap());
    let changelog_path = manifest_dir.join("CHANGELOG.md");
    println!("cargo:rerun-if-changed=CHANGELOG.md");
    println!("cargo:rerun-if-env-changed=CARGO_PKG_VERSION");
    let version = std::env::var("CARGO_PKG_VERSION").expect("CARGO_PKG_VERSION");
    let source = std::fs::read_to_string(&changelog_path).expect("read CHANGELOG.md");
    let stamped = stamp_changelog_version(&source, &version);
    let out_dir = PathBuf::from(std::env::var("OUT_DIR").unwrap());
    std::fs::write(out_dir.join("patch_notes.md"), stamped).expect("write patch_notes.md");
}

fn main() {
    println!("cargo:rerun-if-changed=build.rs");
    embed_patch_notes();
    // Rune's debug DirectComposition window setup needs more than the linker's default
    // 1 MiB main-thread stack on Windows. Reserve a comfortable 8 MiB stack.
    if std::env::var("CARGO_CFG_TARGET_OS").as_deref() == Ok("windows")
        && std::env::var("CARGO_CFG_TARGET_ENV").as_deref() == Ok("msvc")
    {
        println!("cargo:rustc-link-arg-bins=/STACK:8388608");
        embed_windows_icon();
    }
}
