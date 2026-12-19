use std::env;
use std::ffi::OsString;
use std::io::{self, Write};
use std::path::Path;
use std::process::{Command, Stdio};

use anyhow::{Context, Result, bail};

use crate::source::{files, relative};
use crate::{changes, live_tests};

pub const NSH_VERSION: &str = "0.10.1";
const APP: &str = "app";
pub const NATIVE: &str = "app/ext/s1-native/Cargo.toml";
const TARGET_DIR: &str = "app/target";
const BUILD_OUT: &str = "app/.nsh/out";
const ON_DEMAND: [&str; 3] = ["ext", ".nsh", "visual"];
const TYPED_INPUTS: [&str; 5] = [
    "app/",
    "crates/s1-client-core/",
    "crates/s1-protocol/",
    "crates/s1-transport/",
    "crates/s1-wire/",
];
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

fn require_nsh() -> Result<()> {
    let version = nsh_version()?;
    if version != NSH_VERSION {
        bail!(
            "nsh {version} is installed but app/ext/s1-native pins nsh-core ={NSH_VERSION}. {}",
            install_hint()
        );
    }
    Ok(())
}

fn typecheck(root: &Path) -> Result<bool> {
    step(
        "nsh check app",
        Command::new("nsh").args(["check", APP]).current_dir(root),
    )
}

pub fn typecheck_changes(root: &Path) -> Result<bool> {
    if env::var_os("CI").is_some() {
        println!("nsh check: the CI App job runs it in check-app");
        return Ok(true);
    }
    let Some(changes) = changes::since_upstream(root)? else {
        println!("nsh check: skipped, no merge base with origin/main");
        return Ok(true);
    };
    if !changes.touches(&TYPED_INPUTS) {
        println!("nsh check: skipped, nothing under app/ or the crates s1-native uses changed");
        return Ok(true);
    }
    require_nsh()?;
    typecheck(root)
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
            "check-app: fix this build stderr warning (exceptions: {}): {warning}",
            EXPECTED_WARNINGS.join(" / ")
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
        .collect()
}

fn tests(root: &Path, shard: Option<Shard>) -> Result<bool> {
    let live = live_tests::check(root)?;
    if !live.is_empty() {
        for problem in &live {
            eprintln!("{problem}");
        }
        eprintln!(
            "check-app: refusing to run `nsh test` until every test file has an isolated runner"
        );
        return Ok(false);
    }
    let mut files = headless_tests(root);
    if let Some(shard) = shard {
        let weighted = files
            .into_iter()
            .map(|file| Ok((root.join(&file).metadata()?.len(), file)))
            .collect::<Result<Vec<_>>>()?;
        files = shard.pick(weighted);
        println!(
            "check-app: shard {}/{} runs {} test file(s)",
            shard.index,
            shard.count,
            files.len()
        );
        if files.is_empty() {
            return Ok(true);
        }
    }
    test_app(root, files.into_iter())
}

fn test_app_args(mut args: impl Iterator<Item = String>) -> Result<(Vec<String>, Option<String>)> {
    let mut files = Vec::new();
    let mut target = None;
    while let Some(arg) = args.next() {
        let value = if arg == "--target" {
            args.next().context("--target requires web or macos")?
        } else if let Some(value) = arg.strip_prefix("--target=") {
            value.to_owned()
        } else {
            if arg.starts_with('-') {
                bail!("unsupported test-app option {arg}; use --target web or --target macos");
            }
            files.push(arg);
            continue;
        };
        if !matches!(value.as_str(), "web" | "macos") {
            bail!("unsupported test-app target {value}; use web or macos");
        }
        if target.replace(value).is_some() {
            bail!("--target may be specified once");
        }
    }
    Ok((files, target))
}

pub fn test_app(root: &Path, args: impl Iterator<Item = String>) -> Result<bool> {
    let (files, target) = test_app_args(args)?;
    let app = s1_protocol::platform::canonicalize(root.join(APP))?;
    let mut selected = Vec::new();
    for file in files {
        let input = Path::new(&file);
        let path = if input.starts_with(APP) {
            root.join(input)
        } else {
            app.join(input)
        };
        let path = s1_protocol::platform::canonicalize(&path).with_context(|| {
            format!("missing test file {file}; use cargo xtask test-app <file>")
        })?;
        let shown = app_test_name(&app, &path)?;
        if !path.is_file() || !(shown.ends_with(".test.tsx") || shown.ends_with(".test.ts")) {
            bail!("{shown}: choose a .test.ts or .test.tsx file inside app/");
        }
        if target.as_deref() == Some("web") && live_tests::LIVE_TESTS.contains(&shown.as_str()) {
            bail!("live Chromium tests run with npm --prefix tests/web test");
        }
        if target.as_deref() != Some("web") && live_tests::WEB_FIXTURES.contains(&shown.as_str()) {
            bail!("{shown} drives the Web bridge: run it with --target web");
        }
        let problems = live_tests::check_file(root, &root.join(&shown))?;
        if !problems.is_empty() {
            bail!("{}", problems.join("\n"));
        }
        selected.push(shown);
    }
    if selected.is_empty() {
        bail!("usage: cargo xtask test-app <file>... [--target web|macos]");
    }
    let archiver =
        if target.as_deref() == Some("web") && env::var_os("AR_wasm32_unknown_unknown").is_none() {
            let output = Command::new("rustc")
                .args(["--print", "target-libdir"])
                .output()?;
            let libdir = String::from_utf8(output.stdout)?;
            let dir = Path::new(libdir.trim())
                .parent()
                .context("rustc did not report its target library directory")?;
            let path = dir.join("bin/llvm-ar");
            if !path.is_file() {
                bail!("llvm-ar is missing: rustup component add llvm-tools");
            }
            Some(path)
        } else {
            None
        };
    let mut failed = Vec::new();
    for file in selected {
        if live_tests::LIVE_TESTS.contains(&file.as_str()) {
            let mut runner = Command::new(root.join("scripts/shots.sh"));
            runner.arg(&file).current_dir(root);
            if let Some(target) = &target {
                runner.arg(target);
            }
            let label = format!("isolated {file}");
            if !step(&label, &mut runner)? {
                failed.push(label);
            }
            continue;
        }
        let home = tempfile::Builder::new().prefix("s1.").tempdir_in("/tmp")?;
        let mut command = Command::new("nsh");
        command
            .args(["test", &file])
            .env("S1_HOME", home.path())
            .env_remove("S1_SOCKET")
            .current_dir(root);
        if let Some(archiver) = &archiver {
            command.env("AR_wasm32_unknown_unknown", archiver);
        }
        let mut label = format!("nsh test {file}");
        if let Some(target) = &target {
            command.args(["--target", target]);
            label.push_str(&format!(" --target {target}"));
        }
        if !step(&label, &mut command)? {
            failed.push(label);
        }
    }
    if !failed.is_empty() {
        eprintln!("check-app: {} test file(s) failed:", failed.len());
        for label in &failed {
            eprintln!("  {label}");
        }
    }
    Ok(failed.is_empty())
}

fn app_test_name(app: &Path, path: &Path) -> Result<String> {
    if !path.starts_with(app) {
        bail!("choose a test file inside app/");
    }
    Ok(format!("app/{}", relative(app, path)))
}

const USAGE: &str = "usage: cargo xtask check-app [static | tests [K/N]]";

pub fn run(root: &Path, mut args: impl Iterator<Item = String>) -> Result<bool> {
    let part = args.next();
    let shard = args.next();
    if args.next().is_some() {
        bail!("{USAGE}");
    }
    require_nsh()?;
    let passed = match (part.as_deref(), shard) {
        (None, None) => static_checks(root)? && tests(root, None)?,
        (Some("static"), None) => static_checks(root)?,
        (Some("tests"), shard) => tests(root, shard.as_deref().map(Shard::parse).transpose()?)?,
        _ => bail!("{USAGE}"),
    };
    if passed {
        println!("check-app: ok");
    }
    Ok(passed)
}

fn static_checks(root: &Path) -> Result<bool> {
    Ok(step(
        "cargo fmt (s1-native)",
        cargo()
            .args(["fmt", "--check", "--manifest-path", NATIVE])
            .current_dir(root),
    )? && typecheck(root)?
        && build(root)?
        && step(
            "cargo clippy (s1-native)",
            cargo()
                .args(["clippy", "--locked", "--all-targets"])
                .args(["--manifest-path", NATIVE, "--target-dir", TARGET_DIR])
                .args(["--", "-D", "warnings"])
                .current_dir(root),
        )?
        && step(
            "cargo clippy (s1-native, production lints)",
            Command::new(root.join(crate::ci::PRODUCTION_CLIPPY))
                .args([
                    "--lib",
                    "--manifest-path",
                    NATIVE,
                    "--target-dir",
                    TARGET_DIR,
                ])
                .current_dir(root),
        )?)
}

#[derive(Clone, Copy, Debug, PartialEq)]
struct Shard {
    index: usize,
    count: usize,
}

impl Shard {
    fn parse(text: &str) -> Result<Self> {
        let parsed = text
            .split_once('/')
            .and_then(|(index, count)| Some((index.parse().ok()?, count.parse().ok()?)));
        match parsed {
            Some((index, count)) if (1..=count).contains(&index) => Ok(Self { index, count }),
            _ => bail!("shard {text} is not K/N with 1 <= K <= N; {USAGE}"),
        }
    }

    fn pick(self, weighted: Vec<(u64, String)>) -> Vec<String> {
        let mut weighted = weighted;
        weighted.sort_by(|a, b| b.0.cmp(&a.0).then_with(|| a.1.cmp(&b.1)));
        let mut loads = vec![0_u64; self.count];
        let mut picked = Vec::new();
        for (weight, file) in weighted {
            let lightest = (0..self.count)
                .min_by_key(|&shard| (loads[shard], shard))
                .unwrap_or(0);
            loads[lightest] += weight.max(1);
            if lightest + 1 == self.index {
                picked.push(file);
            }
        }
        picked.sort();
        picked
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn nested_test_names_always_use_the_isolated_runner_registry_format() {
        let app = Path::new("app");
        let nested = app.join(r"visual\walk.test.tsx");
        let name = app_test_name(app, &nested).unwrap();
        assert!(live_tests::LIVE_TESTS.contains(&name.as_str()));
        assert!(app_test_name(app, Path::new("elsewhere/test.ts")).is_err());
    }

    #[test]
    fn shards_split_by_weight_and_cover_every_file() {
        let weighted = || {
            vec![
                (1200, "app/App.test.tsx".to_owned()),
                (200, "app/Picker.test.tsx".to_owned()),
                (150, "app/Chrome.test.tsx".to_owned()),
                (100, "app/a.test.ts".to_owned()),
                (90, "app/b.test.ts".to_owned()),
            ]
        };
        let shards: Vec<_> = (1..=3)
            .map(|index| Shard { index, count: 3 }.pick(weighted()))
            .collect();
        assert_eq!(shards[0], ["app/App.test.tsx"]);
        let mut all: Vec<_> = shards.concat();
        all.sort();
        let mut expected: Vec<_> = weighted().into_iter().map(|(_, file)| file).collect();
        expected.sort();
        assert_eq!(all, expected);
    }

    #[test]
    fn rejects_shards_outside_their_count() {
        assert_eq!(Shard::parse("2/3").ok(), Some(Shard { index: 2, count: 3 }));
        for text in ["0/3", "4/3", "3", "a/b"] {
            assert!(Shard::parse(text).is_err(), "{text}");
        }
    }

    #[test]
    fn accepts_supported_test_targets_with_files() {
        for (args, target) in [
            (
                vec!["One.test.tsx", "Two.test.tsx", "--target", "web"],
                "web",
            ),
            (
                vec!["--target=macos", "One.test.tsx", "Two.test.tsx"],
                "macos",
            ),
        ] {
            let (files, actual) = test_app_args(args.into_iter().map(str::to_owned)).unwrap();
            assert_eq!(files, ["One.test.tsx", "Two.test.tsx"]);
            assert_eq!(actual.as_deref(), Some(target));
        }
    }

    #[test]
    fn validates_the_whole_selection_before_launching_nsh() {
        let dir = tempfile::tempdir().unwrap();
        let root = dir.path();
        let app = root.join("app");
        std::fs::create_dir_all(app.join("visual")).unwrap();
        for file in [
            "app/Safe.test.tsx",
            "Outside.test.tsx",
            live_tests::LIVE_TESTS[0],
        ] {
            std::fs::write(root.join(file), "").unwrap();
        }
        std::fs::write(
            app.join("Risk.test.tsx"),
            "import { open as launch } from 'nsh/test'; launch('App');",
        )
        .unwrap();
        for (files, hint) in [
            (vec![], "usage"),
            (
                vec!["Safe.test.tsx", "Missing.test.tsx"],
                "missing test file",
            ),
            (vec!["../Outside.test.tsx"], "inside app/"),
            (vec!["app/Risk.test.tsx"], "register the live app test"),
            (
                vec!["Safe.test.tsx", "--target", "android"],
                "unsupported test-app target android",
            ),
            (vec!["Safe.test.tsx", "--target"], "requires web or macos"),
            (
                vec!["Safe.test.tsx", "--target", "web", "--target=macos"],
                "may be specified once",
            ),
            (
                vec!["Safe.test.tsx", "--browser", "Chrome"],
                "unsupported test-app option --browser",
            ),
            (
                vec!["--target", "web", "Safe.test.tsx", "Risk.test.tsx"],
                "register the live app test",
            ),
        ] {
            let err = test_app(root, files.into_iter().map(str::to_owned)).unwrap_err();
            assert!(err.to_string().contains(hint), "{err}");
        }
    }
}
