use std::collections::BTreeSet;
use std::fs;
use std::net::Ipv4Addr;
use std::path::Path;
use std::sync::LazyLock;

use anyhow::Result;
use fancy_regex::Regex;

use crate::changes::{self, Commit};
use crate::source::{LineIndex, files, relative};

const VENDORED: &[&str] = &[
    "app/.nsh",
    "app/assets/emoji",
    "app/assets/file-icons",
    "app/assets/logos",
    "app/assets/mermaid",
];
const OWN_TESTS: &str = "xtask/src/public.rs";
const PLACEHOLDER_USERS: &[&str] = &[
    "cloud",
    "deploy",
    "dev",
    "developer",
    "me",
    "name",
    "repo",
    "reports",
    "runner",
    "runneradmin",
    "test",
    "user",
];
const IDENTITY: &str = r#"Switch to the noreply address: `git config user.email "$(gh api user --jq '"\(.id)+\(.login)@users.noreply.github.com"')"`, then `git rebase origin/main --exec 'git commit --amend --no-edit --reset-author'`"#;
const EXAMPLE_ADDRESSES: &[&str] = &["1.1.1.1", "1.2.3.4", "8.8.8.8"];
const OUTSIDE_PRIVATE_RANGES: &[&str] =
    &["100.63.10.4", "100.128.0.1", "172.32.0.1", "192.169.1.7"];

struct Private {
    what: &'static str,
    pattern: &'static str,
    real: fn(before: &str, hit: &str) -> bool,
    fix: &'static str,
}

const PRIVATE: &[Private] = &[
    Private {
        what: "a home folder",
        pattern: r"(?:/Users/|/home/|[A-Z]:\\{1,2}Users\\{1,2})\w[\w-]*",
        real: |before, hit| {
            let name = hit.rsplit(['/', '\\']).next().unwrap_or_default();
            let mut before = before.chars().rev();
            let (last, previous) = (before.next(), before.next());
            let word =
                |c: Option<char>| c.is_some_and(|c| c.is_alphanumeric() || "_$})".contains(c));
            let closing = matches!(last, Some('"' | '\'')) && word(previous);
            let relative = word(last) || matches!(last, Some('.' | '/' | '-')) || closing;
            !relative && name.len() > 1 && !PLACEHOLDER_USERS.contains(&name)
        },
        fix: "write /Users/me or /home/user",
    },
    Private {
        what: "the name of a computer",
        pattern: r"(?i)\b[\w-]*(?:macbook|imac|mac-?(?:mini|pro|studio))[\w-]*\.local\b|\b[\w-]+\.tail[0-9a-f]{5,}\.ts\.net\b",
        real: |_, _| true,
        fix: "use a made-up name that ends in .invalid",
    },
    Private {
        what: "a personal mailbox",
        pattern: r"(?i)[\w.+-]+@(?:gmail|googlemail|outlook|hotmail|live|msn|icloud|me|mac|yahoo|ymail|proton|protonmail|pm|qq|vip\.qq|foxmail|163|126|yeah|sina|aliyun|hey|fastmail|gmx)\.(?:com|cn|me|net|de)\b",
        real: |_, _| true,
        fix: "use an address at example.com",
    },
    Private {
        what: "a credential",
        pattern: r"-----BEGIN [A-Z ]*PRIVATE KEY-----|\b(?:gh[pousr]_[A-Za-z0-9]{36}|github_pat_\w{40,}|sk-ant-[\w-]{20,}|sk-(?:proj-)?[A-Za-z0-9]{32,}|AKIA[0-9A-Z]{16}|xox[baprs]-\w{10,}|sk_(?:live|test)_\w{20,}|whsec_\w{20,}|AIza[\w-]{35}|npg_\w{12,})",
        real: |_, hit| {
            let hit = hit.to_lowercase();
            !["ant-test", "fake", "example"]
                .iter()
                .any(|sample| hit.contains(sample))
        },
        fix: "remove it, revoke it at its issuer and read it from the environment",
    },
    Private {
        what: "a public IP address",
        pattern: r"\d{1,3}(?:\.\d{1,3}){3}",
        real: |before, hit| {
            let whole = !before.ends_with(|c: char| c.is_alphanumeric() || "_.-".contains(c));
            let example = EXAMPLE_ADDRESSES.contains(&hit) || OUTSIDE_PRIVATE_RANGES.contains(&hit);
            whole && !example && hit.parse().is_ok_and(reachable)
        },
        fix: "use one from 192.0.2.0/24, 198.51.100.0/24 or 203.0.113.0/24",
    },
];

static PATTERNS: LazyLock<Vec<(&Private, Regex)>> = LazyLock::new(|| {
    PRIVATE
        .iter()
        .map(|rule| {
            (
                rule,
                Regex::new(rule.pattern).expect("private data pattern"),
            )
        })
        .collect()
});

fn reachable(address: Ipv4Addr) -> bool {
    let [first, second, ..] = address.octets();
    let shared = first == 100 && (64..128).contains(&second);
    let benchmarking = first == 198 && (18..20).contains(&second);
    !(shared
        || benchmarking
        || address.is_private()
        || address.is_loopback()
        || address.is_link_local()
        || address.is_documentation()
        || address.is_unspecified()
        || address.is_broadcast()
        || address.is_multicast())
}

fn scan(text: &str) -> Vec<(usize, &'static Private)> {
    let followed = |end: usize| {
        let mut rest = text[end..].chars();
        rest.next()
            .is_some_and(|c| c == '.' && rest.next().is_some_and(|c| c.is_ascii_digit()))
    };
    PATTERNS
        .iter()
        .flat_map(|(rule, pattern)| {
            pattern
                .find_iter(text)
                .filter_map(Result::ok)
                .filter(|hit| (rule.real)(&text[..hit.start()], hit.as_str()))
                .filter(|hit| !followed(hit.end()))
                .map(|hit| (hit.start(), *rule))
        })
        .collect()
}

fn in_files(root: &Path) -> Vec<String> {
    let skip: Vec<_> = VENDORED.iter().map(|path| root.join(path)).collect();
    let mut problems = Vec::new();
    for path in files(root, &skip) {
        let shown = relative(root, &path);
        if shown == OWN_TESTS || shown.ends_with(".lock") || shown.ends_with("package-lock.json") {
            continue;
        }
        let Ok(text) = fs::read_to_string(&path) else {
            continue;
        };
        let lines = LineIndex::new(&text);
        problems.extend(scan(&text).into_iter().map(|(offset, rule)| {
            let line = lines.position(offset).0;
            format!("{shown}:{line}: {}; {}", rule.what, rule.fix)
        }));
    }
    problems
}

fn anonymous(address: &str) -> bool {
    address.ends_with("@users.noreply.github.com")
        || address.starts_with("noreply@")
        || address.ends_with(".invalid")
}

fn in_commits(commits: &[Commit]) -> Vec<String> {
    let mut problems = BTreeSet::new();
    for commit in commits {
        let id = &commit.id;
        if commit.committer != "noreply@github.com"
            && !(anonymous(&commit.author) && anonymous(&commit.committer))
        {
            problems.insert(format!(
                "commit {id}: carries a private e-mail address. {IDENTITY}"
            ));
        }
        for (_, rule) in scan(&commit.message) {
            problems.insert(format!(
                "commit {id}: the message has {}; {}",
                rule.what, rule.fix
            ));
        }
    }
    problems.into_iter().collect()
}

pub fn run(root: &Path) -> Result<bool> {
    let mut problems = in_files(root);
    if let Some(changes) = changes::since_upstream(root)? {
        problems.extend(in_commits(&changes.commits(root)?));
    }
    for problem in &problems {
        eprintln!("{problem}");
    }
    if problems.is_empty() {
        println!("check-public: ok");
    } else {
        eprintln!(
            "check-public: {} problem(s). Everything pushed here is public for good.",
            problems.len()
        );
    }
    Ok(problems.is_empty())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn found(text: &str) -> Vec<&'static str> {
        scan(text).into_iter().map(|(_, rule)| rule.what).collect()
    }

    #[test]
    fn personal_data_is_found() {
        for (text, what) in [
            ("open /Users/jane/work", "a home folder"),
            ("\"/home/jane.doe/x\"", "a home folder"),
            (r"C:\\Users\\Jane\\x", "a home folder"),
            ("ssh janes-MacBook-Pro.local", "the name of a computer"),
            ("https://box.tail1a2b3c.ts.net", "the name of a computer"),
            ("Jane <jane.doe@gmail.com>", "a personal mailbox"),
            ("ghp_0123456789abcdefghijklmnopqrstuvwxyz", "a credential"),
            ("-----BEGIN PRIVATE KEY-----", "a credential"),
            ("connect 52.10.20.30:22", "a public IP address"),
            ("http://52.10.20.30/x", "a public IP address"),
        ] {
            assert_eq!(found(text), [what], "{text}");
        }
    }

    #[test]
    fn placeholders_and_private_networks_pass() {
        for text in [
            "/Users/me/x /home/user/x /home/u/x C:\\Users\\me\\x",
            "$root/home/settings.json \"$work\"/home/worktrees",
            "https://studio.tail1.ts.net printer.local",
            "me@example.com git@github.com noreply@anthropic.com",
            "sk-ant-test-0123456789abcdef",
            "127.0.0.1 10.1.2.3 192.168.1.9 100.65.5.2 203.0.113.10 8.8.8.8",
            "126.0.6478.126 v1.2.3.40 0.52.10.20.30",
            "sk-proj-FAKEondisk0000000000000000000000000000000000001",
        ] {
            assert_eq!(found(text), Vec::<&str>::new(), "{text}");
        }
    }

    #[test]
    fn commits_need_a_noreply_identity_unless_github_made_them() {
        let commit = |author: &str, committer: &str, message: &str| Commit {
            id: "abc1234".into(),
            author: author.into(),
            committer: committer.into(),
            message: message.into(),
        };
        let mine = "1+me@users.noreply.github.com";
        assert!(in_commits(&[commit(mine, mine, "Fix it")]).is_empty());
        assert!(in_commits(&[commit("me@corp.example", "noreply@github.com", "Merge")]).is_empty());
        let private = in_commits(&[commit(mine, "me@corp.example", "Fix it")]);
        assert!(private[0].starts_with("commit abc1234: carries a private e-mail address."));
        assert!(!private[0].contains("me@corp.example"));
        let message = in_commits(&[commit(mine, mine, "Seen on /Users/jane/work")]);
        assert_eq!(
            message,
            ["commit abc1234: the message has a home folder; write /Users/me or /home/user"]
        );
    }
}
