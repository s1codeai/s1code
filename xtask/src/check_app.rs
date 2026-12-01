use std::env;
use std::path::Path;
use std::process::Command;

use anyhow::{Context, Result, bail};

pub const NSH_VERSION: &str = "0.7.2";
const NATIVE: &str = "app/ext/s1-native/Cargo.toml";

fn nsh_version() -> Result<String> {
    let output = Command::new("nsh").arg("--version").output();
    let Ok(output) = output else {
        bail!(
            "nsh is not installed. Install NSH {NSH_VERSION}: curl -fsSL https://nsh.dev/install.sh | NSH_VERSION=v{NSH_VERSION} sh"
        );
    };
    if !output.status.success() {
        bail!(
            "`nsh --version` failed: {}",
            String::from_utf8_lossy(&output.stderr).trim()
        );
    }
    let text = String::from_utf8_lossy(&output.stdout);
    text.split_whitespace()
        .find(|word| word.chars().next().is_some_and(|c| c.is_ascii_digit()))
        .map(str::to_owned)
        .context("could not read the version from `nsh --version`")
}

fn step(name: &str, command: &mut Command) -> Result<bool> {
    println!("==> {name}");
    let status = command
        .status()
        .with_context(|| format!("starting `{name}`"))?;
    if !status.success() {
        eprintln!("check-app: step `{name}` failed");
    }
    Ok(status.success())
}

pub fn run(root: &Path) -> Result<bool> {
    let version = nsh_version()?;
    if version != NSH_VERSION {
        bail!(
            "nsh {version} is installed but app/ext/s1-native pins nsh-core ={NSH_VERSION}. Install NSH {NSH_VERSION}: curl -fsSL https://nsh.dev/install.sh | NSH_VERSION=v{NSH_VERSION} sh"
        );
    }
    let cargo = env::var_os("CARGO").unwrap_or_else(|| "cargo".into());
    let passed = step(
        "nsh check app",
        Command::new("nsh").args(["check", "app"]).current_dir(root),
    )? && step(
        "cargo clippy (s1-native)",
        Command::new(&cargo)
            .args([
                "clippy",
                "--locked",
                "--all-targets",
                "--manifest-path",
                NATIVE,
            ])
            .args(["--", "-D", "warnings"])
            .current_dir(root),
    )?;
    if passed {
        println!("check-app: ok");
    }
    Ok(passed)
}
