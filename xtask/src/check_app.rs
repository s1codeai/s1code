use std::env;
use std::ffi::OsString;
use std::io::{self, Write};
use std::path::Path;
use std::process::{Command, Stdio};

use anyhow::{Context, Result, bail};

use crate::live_tests;
use crate::source::{files, relative};

pub const NSH_VERSION: &str = "0.7.2";
const APP: &str = "app";
const NATIVE: &str = "app/ext/s1-native/Cargo.toml";
const TARGET_DIR: &str = "app/target";
const BUILD_OUT: &str = "app/.nsh/out";
const ON_DEMAND: [&str; 3] = ["ext", ".nsh", "visual"];
const EXPECTED_WARNINGS: [&str; 2] = [
    "without a doc comment, which TSX sees in its declarations",
    "WebKitGTK 6.0 is not installed",
];

fn install_hint() -> String {
    format!(
        "Install NSH {NSH_VERSION}: curl -fsSL https://nsh.dev/install.sh | NSH_VERSION=v{NSH_VERSION} sh (https://nsh.dev/docs/installation)"
    )
}

fn nsh_version() -> Result<String> {
    let output = match Command::new("nsh").arg("--version").output() {
        Ok(output) => output,
        Err(error) if error.kind() == io::ErrorKind::NotFound => {
            bail!("nsh is not installed. {}", install_hint())
        }
        Err(error) => return Err(error).context("running `nsh --version`"),
    };
    if !output.status.success() {
        bail!(
            "`nsh --version` failed: {}",
            String::from_utf8_lossy(&output.stderr).trim()
        );
    }
    let text = String::from_utf8_lossy(&output.stdout);
    text.split_whitespace()
        .find(|word| word.starts_with(|c: char| c.is_ascii_digit()))
        .map(str::to_owned)
        .context("could not read the version from `nsh --version`")
}

fn cargo() -> Command {
    Command::new(env::var_os("CARGO").unwrap_or_else(|| OsString::from("cargo")))
}

fn report(name: &str, passed: bool) -> bool {
    if !passed {
        eprintln!("check-app: step `{name}` failed");
    }
    passed
}

fn step(name: &str, command: &mut Command) -> Result<bool> {
    println!("==> {name}");
    let status = command
        .status()
        .with_context(|| format!("starting `{name}`"))?;
    Ok(report(name, status.success()))
}

fn build(root: &Path) -> Result<bool> {
    let name = "nsh build app";
    println!("==> {name}");
    let output = Command::new("nsh")
        .args(["build", "--out", BUILD_OUT, APP])
        .current_dir(root)
        .stdout(Stdio::inherit())
        .output()
        .with_context(|| format!("starting `{name}`"))?;
    io::stderr().write_all(&output.stderr)?;
    let log = String::from_utf8_lossy(&output.stderr);
    let warnings: Vec<&str> = log
        .lines()
        .map(str::trim_start)
        .filter(|line| {
            line.starts_with("warn ")
                && !EXPECTED_WARNINGS
                    .iter()
                    .any(|expected| line.contains(expected))
        })
        .collect();
    for warning in &warnings {
        eprintln!(
            "check-app: NSH treats every `nsh build` warning as a finding; fix it: {warning}"
        );
    }
    Ok(report(name, output.status.success() && warnings.is_empty()))
}

fn headless_tests(root: &Path) -> Vec<String> {
    let app = root.join(APP);
    let skip: Vec<_> = ON_DEMAND.iter().map(|dir| app.join(dir)).collect();
    files(&app, &skip)
        .iter()
        .map(|path| relative(root, path))
        .filter(|shown| shown.ends_with(".test.tsx") || shown.ends_with(".test.ts"))
        .filter(|shown| !live_tests::LIVE_TESTS.contains(&shown.as_str()))
        .collect()
}

fn tests(root: &Path) -> Result<bool> {
    let live = live_tests::check(root)?;
    if !live.is_empty() {
        for problem in &live {
            eprintln!("{problem}");
        }
        eprintln!(
            "check-app: refusing to run `nsh test` until every test file passes the scene check"
        );
        return Ok(false);
    }
    let mut passed = true;
    for file in headless_tests(root) {
        let name = format!("nsh test {file}");
        passed &= step(
            &name,
            Command::new("nsh").args(["test", &file]).current_dir(root),
        )?;
    }
    Ok(passed)
}

pub fn run(root: &Path) -> Result<bool> {
    let version = nsh_version()?;
    if version != NSH_VERSION {
        bail!(
            "nsh {version} is installed but app/ext/s1-native pins nsh-core ={NSH_VERSION}. {}",
            install_hint()
        );
    }
    let passed = step(
        "cargo fmt (s1-native)",
        cargo()
            .args(["fmt", "--check", "--manifest-path", NATIVE])
            .current_dir(root),
    )? && step(
        "nsh check app",
        Command::new("nsh").args(["check", APP]).current_dir(root),
    )? && build(root)?
        && step(
            "cargo clippy (s1-native)",
            cargo()
                .args(["clippy", "--locked", "--all-targets"])
                .args(["--manifest-path", NATIVE, "--target-dir", TARGET_DIR])
                .args(["--", "-D", "warnings"])
                .current_dir(root),
        )?
        && tests(root)?;
    if passed {
        println!("check-app: ok");
    }
    Ok(passed)
}
