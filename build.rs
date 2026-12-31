use std::{env, path::PathBuf, process::Command};

fn main() {
    println!("cargo:rerun-if-changed=preview");
    println!("cargo:rerun-if-env-changed=DEVELOPER_DIR");
    if env::var_os("CARGO_FEATURE_DESKTOP").is_none()
        || env::var("CARGO_CFG_TARGET_OS").as_deref() != Ok("macos")
    {
        return;
    }
    let arch = match env::var("CARGO_CFG_TARGET_ARCH").as_deref() {
        Ok("aarch64") => "arm64",
        Ok("x86_64") => "x86_64",
        _ => panic!("Unsupported macOS architecture"),
    };
    let out = PathBuf::from(env::var_os("OUT_DIR").unwrap());
    let helper = out.join("StarsPreview");
    let mut cmd = Command::new("xcrun");
    cmd.args([
        "--sdk",
        "macosx",
        "swiftc",
        "-swift-version",
        "5",
        "-target",
    ])
    .arg(format!("{arch}-apple-macosx13.0"))
    .arg("-module-cache-path")
    .arg(out.join("swift-modules"));
    if env::var("PROFILE").as_deref() == Ok("release") {
        cmd.arg("-O");
    }
    let status = cmd
        .args([
            "preview/Checks.swift",
            "preview/Picker.swift",
            "preview/Preview.swift",
            "preview/Resources.swift",
        ])
        .arg("-o")
        .arg(&helper)
        .status()
        .expect("Install Xcode or the Apple Command Line Tools to build StarsPreview");
    assert!(status.success(), "Failed to build StarsPreview");
    println!("cargo:rustc-env=STARS_PREVIEW_BIN={}", helper.display());
}
