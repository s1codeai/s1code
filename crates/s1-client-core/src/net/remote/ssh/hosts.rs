use std::collections::{BTreeSet, HashSet};
use std::path::{Path, PathBuf};

use super::Target;

const MAX_INCLUDE_DEPTH: u8 = 16;

fn words(line: &str) -> Option<(String, Option<Vec<String>>)> {
    let line = line.trim();
    let split = line.find(|c: char| c.is_whitespace() || c == '=')?;
    let keyword = line[..split].to_ascii_lowercase();
    let rest = line[split..].trim_start();
    let mut chars = rest.strip_prefix('=').unwrap_or(rest).chars().peekable();
    let mut args = Vec::new();
    let mut word: Option<String> = None;
    let mut quote = None;
    while let Some(c) = chars.next() {
        match c {
            '\\' if matches!(chars.peek(), Some('"' | '\'' | '\\'))
                || (quote.is_none() && chars.peek() == Some(&' ')) =>
            {
                word.get_or_insert_default().push(chars.next()?);
            }
            c if quote == Some(c) => quote = None,
            '"' | '\'' if quote.is_none() => {
                quote = Some(c);
                word.get_or_insert_default();
            }
            '#' if quote.is_none() && word.is_none() => break,
            c if c.is_whitespace() && quote.is_none() => args.extend(word.take()),
            c => word.get_or_insert_default().push(c),
        }
    }
    args.extend(word);
    Some((keyword, quote.is_none().then_some(args)))
}

fn matches(pattern: &str, name: &str) -> bool {
    let (pattern, name) = (pattern.as_bytes(), name.as_bytes());
    let (mut i, mut j, mut star) = (0, 0, None);
    while j < name.len() {
        if pattern.get(i) == Some(&b'*') {
            i += 1;
            star = Some((i, j));
        } else if pattern
            .get(i)
            .is_some_and(|byte| *byte == b'?' || *byte == name[j])
        {
            i += 1;
            j += 1;
        } else if let Some((resume, skip)) = star {
            i = resume;
            j = skip + 1;
            star = Some((i, j));
        } else {
            return false;
        }
    }
    pattern[i..].iter().all(|&b| b == b'*')
}

fn expand(pattern: &Path) -> Vec<PathBuf> {
    if !pattern
        .as_os_str()
        .as_encoded_bytes()
        .iter()
        .any(|c| matches!(c, b'*' | b'?'))
    {
        return vec![pattern.into()];
    }
    let (Some(parent), Some(name)) = (
        pattern.parent(),
        pattern.file_name().and_then(|s| s.to_str()),
    ) else {
        return Vec::new();
    };
    let mut files = Vec::new();
    for dir in expand(parent) {
        if !name.contains(['*', '?']) {
            files.push(dir.join(name));
            continue;
        }
        let Ok(entries) = std::fs::read_dir(dir) else {
            continue;
        };
        for entry in entries.flatten() {
            if entry.file_name().to_str().is_some_and(|file| {
                (!file.starts_with('.') || name.starts_with('.')) && matches(name, file)
            }) {
                files.push(entry.path());
            }
        }
    }
    files.sort();
    files
}

fn included(pattern: &str, home: &Path) -> Option<Vec<PathBuf>> {
    if pattern.contains(['%', '[']) || pattern.contains("${") {
        return None;
    }
    let path = if let Some(rest) = pattern.strip_prefix("~/") {
        home.join(rest)
    } else if pattern.starts_with('~') {
        return None;
    } else {
        home.join(".ssh").join(pattern)
    };
    Some(expand(&path))
}

fn selected(alias: &str, patterns: &[String]) -> bool {
    let mut matched = false;
    for pattern in patterns {
        if let Some(exclude) = pattern.strip_prefix('!') {
            if matches(exclude, alias) {
                return false;
            }
        } else {
            matched |= matches(pattern, alias);
        }
    }
    matched
}

type Condition = Option<Vec<String>>;

struct Rule {
    conditions: Vec<Condition>,
    key: Option<String>,
    value: Option<String>,
}

#[derive(Default)]
struct Config {
    aliases: BTreeSet<String>,
    seen: HashSet<PathBuf>,
    rules: Vec<Rule>,
}

impl Config {
    fn read(&mut self, home: &Path, path: &Path, inherited: &[Condition], depth: u8) {
        let Ok(path) = s1_protocol::platform::canonicalize(path) else {
            return;
        };
        if !path.is_file() {
            return;
        }
        if depth == 0 || !self.seen.insert(path.clone()) {
            self.rules.push(Rule {
                conditions: inherited.to_vec(),
                key: None,
                value: None,
            });
            return;
        }
        let Ok(text) = std::fs::read_to_string(path) else {
            return;
        };
        let mut conditions = inherited.to_vec();
        conditions.push(Some(vec!["*".into()]));
        for (key, args) in text.lines().filter_map(words) {
            match key.as_str() {
                "host" => {
                    for name in args.iter().flatten() {
                        if !name.contains(['*', '?', '!']) && Target::named(name).is_ok() {
                            self.aliases.insert(name.clone());
                        }
                    }
                    conditions[inherited.len()] = args;
                }
                "match" => conditions[inherited.len()] = None,
                "hostname" | "port" => {
                    let value = args
                        .filter(|args| args.len() == 1)
                        .and_then(|mut args| args.pop());
                    self.rules.push(Rule {
                        conditions: conditions.clone(),
                        key: Some(key),
                        value,
                    });
                }
                "include" => {
                    let paths = args.and_then(|args| {
                        args.iter()
                            .map(|part| included(part, home))
                            .collect::<Option<Vec<_>>>()
                    });
                    if let Some(paths) = paths {
                        for file in paths.into_iter().flatten() {
                            self.read(home, &file, &conditions, depth - 1);
                        }
                    } else {
                        self.rules.push(Rule {
                            conditions: conditions.clone(),
                            key: None,
                            value: None,
                        });
                    }
                }
                _other => (),
            }
        }
    }

    fn value<'a>(&'a self, alias: &str, key: &str, default: &'a str) -> Option<&'a str> {
        for rule in &self.rules {
            if rule.key.as_deref().is_some_and(|k| k != key)
                || rule
                    .conditions
                    .iter()
                    .flatten()
                    .any(|pat| !selected(alias, pat))
            {
                continue;
            }
            if rule.conditions.iter().any(Option::is_none) {
                return None;
            }
            return rule.value.as_deref();
        }
        Some(default)
    }

    fn configured(&self) -> HashSet<(String, Option<u16>)> {
        let mut covered = HashSet::new();
        for alias in &self.aliases {
            let hostname = self
                .value(alias, "hostname", "%h")
                .filter(|v| !v.contains('$') && !v.replace("%h", "").contains('%'))
                .map(|s| s.replace("%h", alias));
            let port = self
                .value(alias, "port", "22")
                .and_then(|port| super::port(port).ok());
            for name in [Some(alias), hostname.as_ref()].into_iter().flatten() {
                covered.insert((name.to_lowercase(), port));
            }
        }
        covered
    }
}

fn known(text: &str) -> impl Iterator<Item = Target> + '_ {
    text.lines()
        .filter_map(|line| {
            let mut words = line.split_whitespace();
            match words.next()? {
                "@cert-authority" => words.next(),
                name if !name.starts_with(['#', '@', '|']) => Some(name),
                _other => None,
            }
        })
        .flat_map(|names| names.split(','))
        .filter(|name| !name.contains(['*', '?', '!']))
        .filter_map(|name| name.parse::<Target>().ok())
        .filter(|target| target.user.is_none())
}

pub fn discover(home: &Path) -> Vec<Target> {
    let ssh = home.join(".ssh");
    let mut config = Config::default();
    config.read(home, &ssh.join("config"), &[], MAX_INCLUDE_DEPTH);
    let destinations = config.configured();
    let names: HashSet<_> = destinations.iter().map(|(name, _)| name.as_str()).collect();
    let mut hosts: Vec<_> = config
        .aliases
        .into_iter()
        .filter_map(|name| Target::named(&name).ok())
        .collect();
    let known_hosts = std::fs::read_to_string(ssh.join("known_hosts")).unwrap_or_default();
    for mut host in known(&known_hosts) {
        let name = host.host.to_lowercase();
        if names.contains(name.as_str())
            && (host.port.is_none()
                || destinations.contains(&(name.clone(), host.port))
                || destinations.contains(&(name, None)))
        {
            continue;
        }
        if host.port == Some(22) && !names.contains(host.host.to_lowercase().as_str()) {
            host.port = None;
        }
        hosts.push(host);
    }
    hosts.sort_by_cached_key(|t| (t.host.to_lowercase(), t.port));
    hosts.dedup_by(|a, b| a.host.eq_ignore_ascii_case(&b.host) && a.port == b.port);
    hosts
}
