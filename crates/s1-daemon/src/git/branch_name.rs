use std::collections::HashSet;
use std::path::Path;

use unicode_normalization::{UnicodeNormalization, char::is_combining_mark};

const PREFIX: &str = "s1code";

pub(crate) fn temporary() -> String {
    let id = uuid::Uuid::new_v4().simple().to_string();
    format!("{PREFIX}/{}", &id[..8])
}

fn temporary_token(branch: &str) -> Option<&str> {
    let branch = branch.trim();
    let split = branch.find(['-', '/'])?;
    let (prefix, rest) = branch.split_at(split);
    let (separator, token) = rest.split_at(1);
    if !(prefix.eq_ignore_ascii_case(PREFIX) || prefix.eq_ignore_ascii_case("t3code")) {
        return None;
    }
    if token.len() == 8 && token.bytes().all(|byte| byte.is_ascii_hexdigit()) {
        return Some(token);
    }
    if prefix.eq_ignore_ascii_case("t3code")
        && separator == "/"
        && token.len() == 36
        && uuid::Uuid::parse_str(token).is_ok_and(|uuid| {
            uuid.get_version() == Some(uuid::Version::Random)
                && uuid.get_variant() == uuid::Variant::RFC4122
        })
    {
        return token.get(..8);
    }
    None
}

pub(crate) fn is_temporary(branch: &str) -> bool {
    temporary_token(branch).is_some()
}

pub(crate) fn flatten_temporary(branch: &str) -> Option<String> {
    temporary_token(branch).map(|token| format!("{PREFIX}-{}", token.to_lowercase()))
}

fn edge(ch: char) -> bool {
    matches!(ch, '.' | '/' | '_' | '-') || ch.is_whitespace()
}

pub(crate) fn sanitize_fragment(raw: &str) -> String {
    let folded: String = raw
        .nfd()
        .filter(|ch| !is_combining_mark(*ch) && !matches!(*ch, '\'' | '"' | '`'))
        .flat_map(char::to_lowercase)
        .collect();
    let mut fragment = String::new();
    for ch in folded.trim_matches(edge).chars() {
        let ch = if ch.is_ascii_alphanumeric() || matches!(ch, '/' | '_' | '-') {
            ch
        } else {
            '-'
        };
        if matches!(ch, '-' | '/') && fragment.ends_with(ch) {
            continue;
        }
        fragment.push(ch);
        if fragment.len() == 64 {
            break;
        }
    }
    fragment = fragment.trim_matches(edge).to_owned();
    if fragment.is_empty() {
        "update".to_owned()
    } else {
        fragment
    }
}

pub(crate) fn desired(raw: &str) -> String {
    format!("{PREFIX}/{}", sanitize_fragment(raw))
}

fn has_parent(branches: &HashSet<String>, desired: &str) -> bool {
    desired
        .match_indices('/')
        .any(|(index, _)| branches.contains(&desired[..index].to_lowercase()))
}

pub(crate) fn flatten_if_blocked(branch: &str, existing: &[String]) -> Option<String> {
    let branches = existing
        .iter()
        .map(|branch| branch.to_lowercase())
        .collect();
    has_parent(&branches, branch)
        .then(|| flatten_temporary(branch))
        .flatten()
}

pub(crate) async fn available(cwd: &Path, suggested: &str) -> Option<String> {
    let existing = crate::git::repo::local_branches(cwd).await;
    resolve_available(&desired(suggested), &existing)
}

pub(crate) fn resolve_available(desired: &str, existing: &[String]) -> Option<String> {
    let branches: HashSet<_> = existing
        .iter()
        .map(|branch| branch.to_lowercase())
        .collect();
    let mut blocked = branches.clone();
    for branch in &branches {
        for (index, _) in branch.match_indices('/') {
            blocked.insert(branch[..index].to_owned());
        }
    }
    let desired = if has_parent(&branches, desired) {
        desired.replace('/', "-")
    } else {
        desired.to_owned()
    };
    if !blocked.contains(&desired.to_lowercase()) {
        return Some(desired);
    }
    (1..=100)
        .map(|suffix| format!("{desired}-{suffix}"))
        .find(|candidate| !blocked.contains(&candidate.to_lowercase()))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn recognizes_temporary_refs_and_flattens_their_tokens() {
        for branch in [
            "s1code/deadbeef",
            " s1code/DEADBEEF ",
            "s1code-deadbeef",
            "t3code/deadbeef",
            "t3code-deadbeef",
        ] {
            assert!(is_temporary(branch));
            assert_eq!(
                flatten_temporary(branch).as_deref(),
                Some("s1code-deadbeef")
            );
        }
        assert_eq!(
            flatten_temporary("t3code/f4ae4e0e-f971-4d48-b4f2-9cf0aa54ab12").as_deref(),
            Some("s1code-f4ae4e0e")
        );
        for branch in [
            "main",
            "s1code/feature/demo",
            "s1code-deadbeef-extra",
            "s1code/f4ae4e0e-f971-4d48-b4f2-9cf0aa54ab12",
            "t3code/f4ae4e0e-f971-1d48-b4f2-9cf0aa54ab12",
            "t3code/f4ae4e0e-f971-4d48-c4f2-9cf0aa54ab12",
        ] {
            assert!(!is_temporary(branch));
        }
        assert!(is_temporary(&temporary()));
    }

    #[test]
    fn generated_names_fold_diacritics_and_avoid_case_and_namespace_conflicts() {
        assert_eq!(desired(" 'Réparer' /// café! "), "s1code/reparer-/-cafe");
        assert_eq!(desired(" 只用中文 "), "s1code/update");
        assert_eq!(sanitize_fragment(&"x".repeat(80)).len(), 64);
        let taken = [
            "S1CODE".into(),
            "S1CODE-fix/child".into(),
            "s1code-fix-1".into(),
        ];
        assert_eq!(
            resolve_available("s1code/fix", &taken).as_deref(),
            Some("s1code-fix-2")
        );
        assert_eq!(
            flatten_if_blocked("s1code/deadbeef", &taken).as_deref(),
            Some("s1code-deadbeef")
        );
    }
}
