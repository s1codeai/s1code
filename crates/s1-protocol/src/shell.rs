const COMPOUND_MARKERS: &[&str] = &["&&", "||", ";", "|", "`", "$(", ">", "<", "\n", "&"];
const PLAIN_PROXIES: &[&str] = &[
    "time",
    "nice",
    "nohup",
    "command",
    "builtin",
    "stdbuf",
    "caffeinate",
];
const VALUE_PROXIES: &[&str] = &["timeout", "gtimeout"];
const RTK: &str = "rtk";
const RTK_RUNNERS: &[&str] = &["run", "bypass", "test", "err", "summary", "proxy"];
const RTK_ALIASES: &[(&str, &str)] = &[("read", "cat"), ("lint", "eslint")];
pub(crate) const DELETE_PROGRAMS: &[&str] = &["rm", "rmdir", "unlink", "shred"];
const SEARCH_PROGRAMS: &[&str] = &["grep", "rg", "ag", "egrep", "fgrep"];
const READ_PROGRAMS: &[&str] = &["cat", "head", "tail", "less", "bat", "nl"];
const LIST_PROGRAMS: &[&str] = &["ls", "tree", "find", "fd"];

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum CommandClass {
    Search { target: String },
    Read { path: Option<String> },
    List { path: Option<String> },
    Delete { paths: Vec<String> },
    Move { from: String, to: String },
}

pub fn is_compact_command(text: &str) -> bool {
    text.trim().eq_ignore_ascii_case("/compact")
}

pub fn classify(command: &str) -> Option<CommandClass> {
    if command.is_empty() || is_compound(command) {
        return None;
    }
    let words = effective_words(command)?;
    let name = program(&words)?;
    let args = &words[1..];
    let operands: Vec<String> = args
        .iter()
        .filter(|a| !a.starts_with('-'))
        .cloned()
        .collect();
    let first_arg = args.first().map(String::as_str);
    Some(match name {
        n if SEARCH_PROGRAMS.contains(&n) => CommandClass::Search {
            target: operands.first().cloned().unwrap_or_else(|| n.to_owned()),
        },
        n if READ_PROGRAMS.contains(&n) => CommandClass::Read {
            path: operands.last().cloned(),
        },
        "sed" if first_arg == Some("-n") => CommandClass::Read {
            path: operands.last().cloned(),
        },
        n if LIST_PROGRAMS.contains(&n) => CommandClass::List {
            path: operands.first().cloned(),
        },
        "git" if first_arg == Some("ls-files") => CommandClass::List { path: None },
        n if DELETE_PROGRAMS.contains(&n) && !operands.is_empty() => {
            CommandClass::Delete { paths: operands }
        }
        "mv" if operands.len() == 2 => {
            let mut operands = operands.into_iter();
            CommandClass::Move {
                from: operands.next()?,
                to: operands.next()?,
            }
        }
        _ => return None,
    })
}

pub fn is_compound(command: &str) -> bool {
    COMPOUND_MARKERS.iter().any(|m| command.contains(m))
}

pub fn split_words(command: &str) -> Option<Vec<String>> {
    let mut words = Vec::new();
    let mut current = String::new();
    let mut in_word = false;
    let mut quote: Option<char> = None;
    let mut chars = command.chars();
    while let Some(c) = chars.next() {
        match (quote, c) {
            (Some(q), c) if c == q => quote = None,
            (Some('"'), '\\') => match chars.next()? {
                escaped @ ('"' | '\\' | '$' | '`') => current.push(escaped),
                other => {
                    current.push('\\');
                    current.push(other);
                }
            },
            (Some(_), c) => current.push(c),
            (None, '\'' | '"') => {
                quote = Some(c);
                in_word = true;
            }
            (None, '\\') => {
                current.push(chars.next()?);
                in_word = true;
            }
            (None, c) if c.is_whitespace() => {
                if in_word {
                    words.push(std::mem::take(&mut current));
                    in_word = false;
                }
            }
            (None, c) => {
                current.push(c);
                in_word = true;
            }
        }
    }
    if quote.is_some() {
        return None;
    }
    if in_word {
        words.push(current);
    }
    Some(words)
}

pub fn effective_words(command: &str) -> Option<Vec<String>> {
    let mut words = split_words(command)?;
    loop {
        drop_assignments(&mut words);
        let Some(first) = words.first() else {
            return Some(words);
        };
        let program = basename(first).to_owned();
        if program == RTK {
            words.remove(0);
            drop_flags(&mut words);
            let Some(sub) = words.first().cloned() else {
                return Some(words);
            };
            if RTK_RUNNERS.contains(&sub.as_str()) {
                words.remove(0);
                drop_flags(&mut words);
            } else if let Some((_, alias)) = RTK_ALIASES.iter().find(|(name, _)| *name == sub) {
                words[0] = (*alias).to_owned();
            }
            continue;
        }
        if program == "env" {
            words.remove(0);
            drop_flags(&mut words);
            continue;
        }
        if PLAIN_PROXIES.contains(&program.as_str()) && words.len() > 1 {
            words.remove(0);
            drop_flags(&mut words);
            continue;
        }
        if VALUE_PROXIES.contains(&program.as_str()) && words.len() > 2 {
            words.remove(0);
            drop_flags(&mut words);
            if !words.is_empty() {
                words.remove(0);
            }
            continue;
        }
        return Some(words);
    }
}

pub fn program(words: &[String]) -> Option<&str> {
    words.first().map(|w| basename(w)).filter(|p| !p.is_empty())
}

fn basename(word: &str) -> &str {
    word.rsplit('/').next().unwrap_or(word)
}

fn drop_assignments(words: &mut Vec<String>) {
    let keep = words
        .iter()
        .position(|w| !is_assignment(w))
        .unwrap_or(words.len());
    words.drain(..keep);
}

fn drop_flags(words: &mut Vec<String>) {
    while let Some(first) = words.first() {
        if !first.starts_with('-') {
            return;
        }
        let short = first.len() == 2;
        words.remove(0);
        if short
            && words
                .first()
                .is_some_and(|w| w.chars().all(|c| c.is_ascii_digit()))
        {
            words.remove(0);
        }
    }
}

fn is_assignment(word: &str) -> bool {
    match word.split_once('=') {
        Some((name, _)) => {
            !name.is_empty()
                && name.chars().all(|c| c.is_ascii_alphanumeric() || c == '_')
                && !name.starts_with(|c: char| c.is_ascii_digit())
        }
        None => false,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn eff(command: &str) -> Vec<String> {
        effective_words(command).unwrap()
    }

    #[test]
    fn quoted_words_are_kept_together() {
        assert_eq!(
            split_words(r#"git commit -m "a b" 'c d'"#).unwrap(),
            vec!["git", "commit", "-m", "a b", "c d"]
        );
        assert!(split_words("unterminated 'quote").is_none());
    }

    #[test]
    fn splits_like_a_posix_shell() {
        assert_eq!(
            split_words(r#" -c model="o3 mini" --flag 'a b' x\ y "q\"t" "a\.b" "#).unwrap(),
            vec![
                "-c",
                "model=o3 mini",
                "--flag",
                "a b",
                "x y",
                "q\"t",
                "a\\.b"
            ]
        );
        assert_eq!(split_words("").unwrap(), Vec::<String>::new());
        assert_eq!(split_words("''").unwrap(), vec![String::new()]);
        assert!(split_words("'open").is_none());
        assert!(split_words("trailing\\").is_none());
    }

    #[test]
    fn rtk_wrappers_are_transparent() {
        assert_eq!(eff("rtk read src/a.rs"), vec!["cat", "src/a.rs"]);
        assert_eq!(
            eff("rtk grep -n TODO src"),
            vec!["grep", "-n", "TODO", "src"]
        );
        assert_eq!(eff("/opt/homebrew/bin/rtk ls -la"), vec!["ls", "-la"]);
        assert_eq!(
            eff("rtk cargo test --release"),
            vec!["cargo", "test", "--release"]
        );
        assert_eq!(eff("rtk test cargo test"), vec!["cargo", "test"]);
        assert_eq!(eff("rtk -v err npm run build"), vec!["npm", "run", "build"]);
        assert_eq!(eff("rtk lint src"), vec!["eslint", "src"]);
        assert_eq!(eff("rtk"), Vec::<String>::new());
    }

    #[test]
    fn generic_proxies_and_env_are_stripped() {
        assert_eq!(eff("RUST_LOG=debug cargo run"), vec!["cargo", "run"]);
        assert_eq!(eff("env -i FOO=1 rm -rf x"), vec!["rm", "-rf", "x"]);
        assert_eq!(eff("time nice -n 5 cargo build"), vec!["cargo", "build"]);
        assert_eq!(eff("timeout 30 rtk read a.txt"), vec!["cat", "a.txt"]);
        assert_eq!(eff("time"), vec!["time"]);
        assert_eq!(program(&eff("/usr/bin/git status")), Some("git"));
    }

    #[test]
    fn classifies_read_search_list_delete_and_move() {
        let class = |c: &str| classify(c);
        assert_eq!(
            class("rg -n TODO src"),
            Some(CommandClass::Search {
                target: "TODO".into()
            })
        );
        assert_eq!(
            class("rtk read src/a.rs"),
            Some(CommandClass::Read {
                path: Some("src/a.rs".into())
            })
        );
        assert_eq!(
            class("sed -n 1,5p a.txt"),
            Some(CommandClass::Read {
                path: Some("a.txt".into())
            })
        );
        assert_eq!(class("ls"), Some(CommandClass::List { path: None }));
        assert_eq!(
            class("git ls-files"),
            Some(CommandClass::List { path: None })
        );
        for program in ["rm -rf", "rmdir", "unlink", "shred -u"] {
            assert_eq!(
                class(&format!("{program} build")),
                Some(CommandClass::Delete {
                    paths: vec!["build".into()]
                }),
                "{program}"
            );
        }
        assert_eq!(
            class("mv a b"),
            Some(CommandClass::Move {
                from: "a".into(),
                to: "b".into()
            })
        );
        assert_eq!(class("rm"), None);
        assert_eq!(class("cat a | head"), None);
        assert_eq!(class("cargo test"), None);
    }

    #[test]
    fn compound_detection() {
        assert!(is_compound("cat a && rm b"));
        assert!(is_compound("ls | head"));
        assert!(!is_compound("cargo test -p s1-daemon"));
    }
}
