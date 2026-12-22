fn main() -> Result<(), Box<dyn std::error::Error>> {
    #[cfg(target_os = "macos")]
    if std::env::var("CARGO_CFG_TARGET_OS")? == "macos" {
        build_swift_bridge()?;
    }
    Ok(())
}

#[cfg(target_os = "macos")]
fn build_swift_bridge() -> Result<(), Box<dyn std::error::Error>> {
    use std::{env, fs, path::PathBuf, process::Command};

    let sources = ["src/browser/Capture.swift", "src/popup/Focus.swift"];
    let bindings = ["src/browser/macos.rs", "src/popup.rs"];
    for path in sources.iter().chain(&bindings) {
        println!("cargo::rerun-if-changed={path}");
    }
    println!("cargo::rerun-if-env-changed=MACOSX_DEPLOYMENT_TARGET");
    let out = PathBuf::from(env::var("OUT_DIR")?);
    swift_bridge_build::parse_bridges(bindings).write_all_concatenated(&out, "appkit");
    let header = out.join("bridge.h");
    fs::write(
        &header,
        "#include \"SwiftBridgeCore.h\"\n#include \"appkit/appkit.h\"\n",
    )?;
    let arch = match env::var("CARGO_CFG_TARGET_ARCH")?.as_str() {
        "aarch64" => "arm64",
        "x86_64" => "x86_64",
        arch => return Err(format!("unsupported macOS architecture {arch}").into()),
    };
    let minimum = env::var("MACOSX_DEPLOYMENT_TARGET").unwrap_or_else(|_| "11.0".into());
    let target = format!("{arch}-apple-macosx{minimum}");
    let compiler = Command::new("xcrun").args(["--find", "swiftc"]).output()?;
    if !compiler.status.success() {
        return Err("could not locate swiftc".into());
    }
    let swift = PathBuf::from(std::str::from_utf8(&compiler.stdout)?.trim());
    let lib = swift
        .parent()
        .ok_or("invalid Swift toolchain")?
        .join("../lib/swift/macosx");
    let status = Command::new("xcrun")
        .args(["--sdk", "macosx", "swiftc"])
        .args([
            "-target",
            &target,
            "-module-name",
            "S1AppKit",
            "-Osize",
            "-whole-module-optimization",
            "-parse-as-library",
            "-emit-library",
            "-static",
            "-import-objc-header",
        ])
        .arg(header)
        .arg(out.join("SwiftBridgeCore.swift"))
        .arg(out.join("appkit/appkit.swift"))
        .args(sources)
        .arg("-o")
        .arg(out.join("libS1AppKit.a"))
        .status()?;
    if !status.success() {
        return Err("Swift bridge compilation failed".into());
    }
    println!("cargo::rustc-link-search=native={}", out.display());
    println!("cargo::rustc-link-search=native={}", lib.display());
    println!("cargo::rustc-link-search=native=/usr/lib/swift");
    println!("cargo::rustc-link-lib=static=S1AppKit");
    Ok(())
}
