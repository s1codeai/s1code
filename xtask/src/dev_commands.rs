use std::{fs, path::Path, process::Command};

use anyhow::{Context, Result, ensure};
use s1_protocol::shell::{effective_words, program, split_words};
use saphyr::{LoadableYamlNode, Yaml};

use crate::{check_app::NSH_VERSION, comments::shell, live_tests::LIVE_TESTS, source::LineIndex};

const TEST: &str = "use cargo xtask test-app <file>";
const NATIVE: &str = "use scripts/native.sh <port> with a port other than 8790";
const STOP: &str = "stop the recorded child PID or the listener on your isolated socket";
const HOME: &str = "use a fresh temporary S1_HOME and unset S1_SOCKET";
const PREVIEW: &str = "use scripts/dev.sh for previews; only scripts/native.sh may call nsh run";
const ISOLATED_RUNNERS: [&str; 2] = ["scripts/shots.sh", "scripts/live-e2e.sh"];
const PACKAGE: &str =
    "use scripts/package-web.sh for the Web site or scripts/package-macos.sh for macOS";

fn rule(command: &str, path: &str, pgrep_pipe: &mut bool, pipe: bool) -> Option<&'static str> {
    let isolated = ISOLATED_RUNNERS.contains(&path);
    let command = command.trim_start();
    let command = ["if ", "then ", "elif ", "do ", "{ ", "! "]
        .iter()
        .find_map(|prefix| command.strip_prefix(prefix))
        .unwrap_or(command);
    let command = command.strip_prefix("exec ").unwrap_or(command);
    let words = effective_words(command)?;
    let name = program(&words);
    let args = words.get(1..).unwrap_or_default();
    let from_pgrep = *pgrep_pipe;
    *pgrep_pipe = pipe && (name == Some("pgrep") || from_pgrep);
    if matches!(name, Some("echo" | "printf")) {
        return None;
    }
    for word in split_words(command)? {
        let value = word
            .split_once('=')
            .map_or(word.as_str(), |(_, value)| value);
        if ["~/.s1code", "$HOME/.s1code", "${HOME}/.s1code"]
            .iter()
            .any(|path| {
                value
                    .strip_prefix(path)
                    .is_some_and(|rest| rest.is_empty() || rest.starts_with('/'))
            })
            || word.starts_with("S1_SOCKET=") && !value.is_empty() && !value.contains('$')
        {
            return Some(HOME);
        }
    }
    match (name, args.first().map(String::as_str)) {
        (Some("nsh"), Some("test")) => {
            if !isolated
                && args.iter().any(|file| {
                    LIVE_TESTS.iter().any(|live| {
                        Path::new(file).ends_with(live.trim_start_matches("app/"))
                            || Path::new(live).file_name() == Some(file.as_ref())
                    })
                })
            {
                return Some("use scripts/shots.sh <name> for registered live files");
            }
            if !args.windows(2).any(|pair| {
                let arg = &pair[1];
                pair[0] != "--target"
                    && !arg.starts_with(['-', '<', '>'])
                    && (arg.ends_with(".ts") || arg.ends_with(".tsx") || arg.starts_with('$'))
            }) {
                return Some(TEST);
            }
        }
        (Some("nsh"), Some("package")) if path != "scripts/package-macos.sh" => {
            return package_rule(path, args);
        }
        (Some("nsh"), Some("run")) => {
            if path != "scripts/native.sh" {
                return Some(PREVIEW);
            }
            let ports: Vec<_> = args
                .iter()
                .enumerate()
                .filter_map(|(i, arg)| {
                    if arg == "--port" {
                        args.get(i + 1).map(String::as_str)
                    } else {
                        arg.strip_prefix("--port=")
                    }
                })
                .collect();
            if ports.is_empty()
                || ports
                    .iter()
                    .any(|p| p.is_empty() || p.parse::<u32>() == Ok(8790))
            {
                return Some(NATIVE);
            }
        }
        (Some("pkill"), _)
            if args
                .iter()
                .any(|arg| arg.starts_with('-') && !arg.starts_with("--") && arg.contains('f')) =>
        {
            return Some(STOP);
        }
        (Some("kill"), _)
            if from_pgrep
                || args
                    .iter()
                    .any(|arg| arg == "$(pgrep" || arg.starts_with("$(pgrep ")) =>
        {
            return Some(STOP);
        }
        (Some("xargs"), _) if from_pgrep && args.iter().any(|arg| arg == "kill") => {
            return Some(STOP);
        }
        _ => {}
    }
    None
}

fn package_rule(path: &str, args: &[String]) -> Option<&'static str> {
    let web = ["package", "app", "--target", "web", "--out", "$out"];
    (path != "scripts/package-web.sh" || args != web).then_some(PACKAGE)
}

fn scan(path: &str, source: &str) -> Vec<String> {
    let index = LineIndex::new(source);
    let mut pgrep_pipe = false;
    let mut problems = Vec::new();
    for (range, pipe) in shell::commands(source) {
        let line = index.position(range.start).0;
        let command = source[range].replace("\\\n", "");
        if let Some(hint) = rule(&command, path, &mut pgrep_pipe, pipe) {
            problems.push(format!("{path}:{line}: {hint}"));
        }
    }
    problems
}

fn workflow(path: &str, source: &str) -> Result<Vec<String>> {
    let mut problems = Vec::new();
    for doc in Yaml::load_from_str(source)? {
        if let Some(version) = doc
            .as_mapping_get("env")
            .and_then(|env| env.as_mapping_get("NSH_VERSION"))
            && version.as_str() != Some(NSH_VERSION)
        {
            problems.push(format!(
                "{path}: set env.NSH_VERSION to {NSH_VERSION} to match xtask/src/check_app.rs"
            ));
        }
        if let Some(jobs) = doc.as_mapping_get("jobs").and_then(Yaml::as_mapping) {
            for (job, body) in jobs {
                for (i, step) in body
                    .as_mapping_get("steps")
                    .and_then(Yaml::as_sequence)
                    .into_iter()
                    .flatten()
                    .enumerate()
                {
                    if let Some(run) = step.as_mapping_get("run").and_then(Yaml::as_str) {
                        let job = job.as_str().unwrap_or("?");
                        problems.extend(scan(&format!("{path} ({job} step {})", i + 1), run));
                    }
                }
            }
        }
    }
    Ok(problems)
}

fn check(root: &Path) -> Result<Vec<String>> {
    let output = Command::new("git")
        .args([
            "ls-files",
            "-z",
            "--",
            "scripts/",
            ".github/workflows/*.yml",
        ])
        .current_dir(root)
        .output()?;
    ensure!(
        output.status.success(),
        "git ls-files failed: {}",
        String::from_utf8_lossy(&output.stderr)
    );
    let mut problems = Vec::new();
    for path in std::str::from_utf8(&output.stdout)?
        .split('\0')
        .filter(|path| !path.is_empty())
    {
        let data = fs::read(root.join(path)).with_context(|| format!("reading {path}"))?;
        let first = data.split(|&b| b == b'\n').next().unwrap_or_default();
        if path.starts_with(".github/") {
            problems.extend(workflow(path, std::str::from_utf8(&data)?)?);
        } else if path.ends_with(".sh") || first.starts_with(b"#!") && first.ends_with(b"sh") {
            problems.extend(scan(path, std::str::from_utf8(&data)?));
        }
    }
    Ok(problems)
}

pub fn run(root: &Path) -> Result<bool> {
    let problems = check(root)?;
    for problem in &problems {
        eprintln!("{problem}");
    }
    Ok(problems.is_empty())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn workflow_nsh_versions_must_match_the_local_runner() {
        let wrong = "env:\n  NSH_VERSION: 0.0.0\njobs: {}\n";
        let problems = workflow("release.yml", wrong).unwrap();
        assert!(problems.iter().any(|line| line.contains("NSH_VERSION")));
        let right = wrong.replace("0.0.0", crate::check_app::NSH_VERSION);
        assert!(workflow("ci.yml", &right).unwrap().is_empty());
    }

    #[test]
    fn scripts_that_start_their_own_daemon_may_run_registered_live_files() {
        let command = "nsh test app/visual/crash-recovery.test.tsx";
        for runner in ISOLATED_RUNNERS {
            assert!(scan(runner, command).is_empty(), "{runner}");
        }
        assert!(!scan("scripts/other.sh", command).is_empty());
    }

    #[test]
    fn recognizes_unsafe_commands() {
        for (command, hint) in [
            ("nsh test", TEST),
            ("env A=b rtk bypass nsh test --target web", TEST),
            ("nsh test --target \"$platform\"", TEST),
            ("nsh run --port 8797", PREVIEW),
            ("nsh package app --target macos", PACKAGE),
            ("pkill -f foo", STOP),
            ("pgrep foo | sort | xargs kill", STOP),
            ("kill -9 $(pgrep foo)", STOP),
            ("cat ~/.s1code/a", HOME),
            ("cd \"$HOME/.s1code\"", HOME),
            ("export S1_SOCKET=/var/run/a", HOME),
            ("echo safe; nsh test # file.tsx", TEST),
            ("nsh test app/visual/settings.test.tsx", "scripts/shots.sh"),
        ] {
            assert!(
                scan("test.sh", command).iter().any(|s| s.contains(hint)),
                "{command}"
            );
        }
    }

    #[test]
    fn native_runner_keeps_its_port_rules() {
        for (command, hint) in [
            ("exec /bin/nsh run --port=8790", NATIVE),
            ("nsh run", NATIVE),
        ] {
            assert!(
                scan("scripts/native.sh", command)
                    .iter()
                    .any(|s| s.contains(hint)),
                "{command}"
            );
        }
        assert!(scan("scripts/native.sh", "nsh run --port \"$1\"").is_empty());
        assert!(
            scan(
                "scripts/package-web.sh",
                r#"nsh package app --target web --out "$out""#
            )
            .is_empty()
        );
        assert!(!scan("scripts/package-web.sh", "nsh package app --target macos").is_empty());
        assert!(scan("scripts/package-macos.sh", "nsh package app --out x").is_empty());
    }

    #[test]
    fn ignores_examples_and_checks_workflow_steps() {
        let source =
            "echo 'pkill -f'; printf '%s' 'nsh test'\ncat <<'EOF'\nnsh test\nEOF\n# nsh run\n";
        assert!(scan("test.sh", source).is_empty());
        let source =
            "env: {run: nsh test}\njobs:\n  app:\n    steps:\n      - run: |\n          nsh test\n";
        assert_eq!(workflow("ci.yml", source).unwrap().len(), 1);
    }

    #[test]
    fn tracked_runners_are_safe() {
        assert_eq!(
            check(&crate::workspace_root()).unwrap(),
            Vec::<String>::new()
        );
    }
}
