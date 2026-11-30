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
            (Some('"'), '\\') => current.push(chars.next()?),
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
    fn compound_detection() {
        assert!(is_compound("cat a && rm b"));
        assert!(is_compound("ls | head"));
        assert!(!is_compound("cargo test -p s1-daemon"));
    }
}
