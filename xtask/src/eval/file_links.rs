use std::sync::LazyLock;

use fancy_regex::Regex;

use super::case::FileLinksExpect;

static FENCE: LazyLock<Regex> =
    LazyLock::new(|| Regex::new(r"^\s{0,3}(`{3,}|~{3,})").expect("fence pattern"));
static CODE_SPAN: LazyLock<Regex> =
    LazyLock::new(|| Regex::new(r"(`+[^`]*`+)").expect("code span pattern"));
static LINK: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(r"\[([^\[\]\n]{1,512})\]\(<?([^()\s<>]+)>?\)").expect("link pattern")
});
static SCHEME: LazyLock<Regex> =
    LazyLock::new(|| Regex::new(r"(?i)^[a-z][a-z0-9+.-]*:").expect("scheme pattern"));
static COLON_LINE: LazyLock<Regex> =
    LazyLock::new(|| Regex::new(r"^(.*?):(\d+)(?::\d+)?$").expect("colon line pattern"));
static HOME: LazyLock<Regex> =
    LazyLock::new(|| Regex::new(r"^/(?:home|Users)/").expect("home pattern"));

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Pill {
    pub source: String,
    pub works: bool,
}

fn percent_decode(text: &str) -> Option<String> {
    let bytes = text.as_bytes();
    let mut out = Vec::with_capacity(bytes.len());
    let mut i = 0;
    while i < bytes.len() {
        if bytes[i] == b'%' {
            let hex = text.get(i + 1..i + 3)?;
            out.push(u8::from_str_radix(hex, 16).ok()?);
            i += 3;
        } else {
            out.push(bytes[i]);
            i += 1;
        }
    }
    String::from_utf8(out).ok()
}

fn file_target(url: &str, root: &str) -> Option<String> {
    let trimmed = url.trim();
    if trimmed.is_empty() {
        return None;
    }
    let mut candidate = match trimmed.strip_prefix("file://") {
        Some(rest) => percent_decode(rest)?,
        None if SCHEME.is_match(trimmed).unwrap_or(false) => return None,
        None => trimmed.to_owned(),
    };
    if let Some(hash) = candidate.find('#') {
        candidate.truncate(hash);
    }
    if let Ok(Some(caps)) = COLON_LINE.captures(&candidate)
        && let Some(path) = caps.get(1).filter(|path| !path.as_str().is_empty())
    {
        candidate = path.as_str().to_owned();
    }
    if candidate.is_empty() {
        return None;
    }
    if candidate.starts_with('/') {
        let base = if root.ends_with('/') {
            root.to_owned()
        } else {
            format!("{root}/")
        };
        candidate = candidate.strip_prefix(&base)?.to_owned();
    } else if let Some(rest) = candidate.strip_prefix("./") {
        candidate = rest.to_owned();
    }
    let normalized = candidate.replace('\\', "/");
    if normalized.is_empty()
        || normalized.starts_with('/')
        || normalized.split('/').any(|part| part == "..")
    {
        return None;
    }
    Some(normalized)
}

fn links_in(text: &str) -> Vec<String> {
    let mut hrefs = Vec::new();
    for found in LINK.captures_iter(text).filter_map(Result::ok) {
        let (Some(whole), Some(href)) = (found.get(0), found.get(2)) else {
            continue;
        };
        if text[..whole.start()].ends_with('!') {
            continue;
        }
        hrefs.push(href.as_str().to_owned());
    }
    hrefs
}

fn markdown_links(markdown: &str) -> Vec<String> {
    let mut fence: Option<String> = None;
    let mut hrefs = Vec::new();
    for line in markdown.split('\n') {
        if let Ok(Some(caps)) = FENCE.captures(line)
            && let Some(marker) = caps.get(1).map(|m| m.as_str().to_owned())
        {
            fence = match fence {
                None => Some(marker),
                Some(open) if marker.starts_with(&open[..1]) && marker.len() >= open.len() => None,
                Some(open) => Some(open),
            };
            continue;
        }
        if fence.is_some() {
            continue;
        }
        for part in CODE_SPAN.split(line).filter_map(Result::ok) {
            hrefs.extend(links_in(part));
        }
    }
    hrefs
}

fn is_path_like(href: &str, cwd: &str) -> bool {
    if let Some(rest) = href.strip_prefix("file://") {
        return is_path_like(rest, cwd);
    }
    if SCHEME.is_match(href).unwrap_or(false) || href.starts_with('#') {
        return false;
    }
    !href.starts_with('/')
        || href.starts_with(&format!("{cwd}/"))
        || HOME.is_match(href).unwrap_or(false)
}

pub fn pills(final_text: &str, cwd: &str, world_files: &[String]) -> Vec<Pill> {
    let files: Vec<String> = world_files
        .iter()
        .map(|file| {
            if file.starts_with('/') {
                file.clone()
            } else {
                format!("{cwd}/{file}")
            }
        })
        .collect();
    let mut seen: Vec<String> = Vec::new();
    let mut pills = Vec::new();
    for href in markdown_links(final_text) {
        if seen.contains(&href) || !is_path_like(&href, cwd) {
            continue;
        }
        seen.push(href.clone());
        let works = file_target(&href, cwd).is_some_and(|relative| {
            let path = format!("{cwd}/{relative}");
            files
                .iter()
                .any(|file| *file == path || file.starts_with(&format!("{path}/")))
        });
        pills.push(Pill {
            source: href,
            works,
        });
    }
    pills
}

pub struct FileLinkCheck {
    pub check: String,
    pub pass: bool,
}

pub fn grade(
    expect: Option<&FileLinksExpect>,
    final_text: Option<&str>,
    cwd: &str,
    world_files: &[String],
) -> Vec<FileLinkCheck> {
    let Some(expect) = expect else {
        return Vec::new();
    };
    let found = pills(final_text.unwrap_or_default(), cwd, world_files);
    let broken: Vec<&str> = found
        .iter()
        .filter(|pill| !pill.works)
        .map(|pill| pill.source.as_str())
        .collect();
    let working = found.len() - broken.len();
    let listed = if broken.is_empty() {
        String::new()
    } else {
        format!(": {}", broken.join(", "))
    };
    vec![
        FileLinkCheck {
            check: format!("fileLinks none broken{listed}"),
            pass: final_text.is_some() && broken.is_empty(),
        },
        FileLinkCheck {
            check: format!("fileLinks >= {} working ({working})", expect.min_working),
            pass: working >= expect.min_working,
        },
    ]
}

#[cfg(test)]
mod tests {
    use super::*;

    const CWD: &str = "/home/user/app";

    fn files() -> Vec<String> {
        vec![
            "packages/server/src/cloud/http.ts".to_owned(),
            "/home/user/work/worker/src/queue.ts".to_owned(),
        ]
    }

    #[test]
    fn markdown_links_under_the_workspace_open_world_files() {
        let text = "See [http.ts:4](/home/user/app/packages/server/src/cloud/http.ts:4) and [rel](packages/server/src/cloud/http.ts).";
        let found = pills(text, CWD, &files());
        assert_eq!(found.len(), 2);
        assert!(found.iter().all(|pill| pill.works));
    }

    #[test]
    fn package_relative_and_outside_links_are_broken_and_code_is_no_pill() {
        let text = "[http.ts](cloud/http.ts), [queue.ts](/home/user/work/worker/src/queue.ts), `cloud/http.ts`, [docs](https://example.com), [sys](/usr/bin/node)\n```\n[x](y.ts)\n```";
        let found = pills(text, CWD, &files());
        assert_eq!(
            found,
            [
                Pill {
                    source: "cloud/http.ts".into(),
                    works: false
                },
                Pill {
                    source: "/home/user/work/worker/src/queue.ts".into(),
                    works: false
                },
            ]
        );
    }

    #[test]
    fn grading_needs_a_final_answer_and_enough_working_pills() {
        let expect = FileLinksExpect { min_working: 1 };
        let checks = grade(Some(&expect), None, CWD, &files());
        assert!(!checks[0].pass && !checks[1].pass);
        let checks = grade(
            Some(&expect),
            Some("[x](packages/server/src/cloud/http.ts)"),
            CWD,
            &files(),
        );
        assert!(checks.iter().all(|check| check.pass));
    }
}
