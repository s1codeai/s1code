use std::sync::LazyLock;

use fancy_regex::Regex;

use super::case::FileLinksExpect;

fn pattern(source: &str) -> Regex {
    Regex::new(source).expect("file link pattern")
}

static FENCE: LazyLock<Regex> = LazyLock::new(|| pattern(r"^\s{0,3}(`{3,}|~{3,})"));
static CODE_SPAN: LazyLock<Regex> = LazyLock::new(|| pattern(r"`+[^`]*`+"));
static LINK: LazyLock<Regex> =
    LazyLock::new(|| pattern(r"\[([^\[\]\n]{1,512})\]\(<?([^()\s<>]+)>?\)"));
static SCHEME: LazyLock<Regex> = LazyLock::new(|| pattern(r"(?i)^[a-z][a-z0-9+.-]*:(.*)$"));
static POSITION_ONLY: LazyLock<Regex> = LazyLock::new(|| pattern(r"^\d+(?::\d+|-\d+)?$"));
static HASH_LINE: LazyLock<Regex> = LazyLock::new(|| pattern(r"(?i)^L?(\d+)(?:-L?\d+)?$"));
static COLON_LINE: LazyLock<Regex> = LazyLock::new(|| pattern(r"^(.*?):(\d+)(?::\d+|-\d+)?$"));
static HOME: LazyLock<Regex> = LazyLock::new(|| pattern(r"^/(?:home|Users)/[^/]+"));
static POSIX_FILE_ROOTS: LazyLock<Regex> = LazyLock::new(|| {
    pattern(
        r"^/(?:Users|home|tmp|var|etc|opt|mnt|Volumes|private|root|usr|bin|sbin|lib|lib64|srv|dev|proc|sys|run|boot|media|workspace|workspaces)/",
    )
});
static FILE_EXTENSION: LazyLock<Regex> = LazyLock::new(|| pattern(r"\.[A-Za-z0-9_-]+$"));
static ANY_EXTENSION: LazyLock<Regex> = LazyLock::new(|| pattern(r"\.[^./\\]+$"));
static ELIDED_SEGMENT: LazyLock<Regex> =
    LazyLock::new(|| pattern(r"(?:^|[\\/])(?:\.{3,}|…)(?:[\\/]|$)"));
static INLINE_POSITION: LazyLock<Regex> =
    LazyLock::new(|| pattern(r"(?i)(?::\d+(?::\d+|-\d+)?|#L\d+(?:C\d+|-L?\d+)?)$"));
static ROOT_ONLY: LazyLock<Regex> = LazyLock::new(|| pattern(r"^(?:~/|\.{1,2}/|/)$"));
static EXPLICIT_PATH: LazyLock<Regex> = LazyLock::new(|| pattern(r"^(?:~/|\.{1,2}/|/)"));
static VERSION_SUFFIX: LazyLock<Regex> = LazyLock::new(|| pattern(r"\d\.\d[^.]*$"));
static NUMERIC_DOTTED: LazyLock<Regex> = LazyLock::new(|| pattern(r"^\d+(?:\.\d+)+$"));
static SPACED_BODY: LazyLock<Regex> = LazyLock::new(|| {
    pattern(
        r"^(?:[\p{L}\p{M}\p{N}._$+@()\[\]-]+(?: +(?!-+\p{L})[\p{L}\p{M}\p{N}._$+@()\[\]-]+)*(?:/|$))+$",
    )
});

const EXTENSIONLESS_FILES: [&str; 27] = [
    "Makefile",
    "makefile",
    "GNUmakefile",
    "Dockerfile",
    "Containerfile",
    "Justfile",
    "justfile",
    "Rakefile",
    "Gemfile",
    "Procfile",
    "Brewfile",
    "Caddyfile",
    "Vagrantfile",
    "Jenkinsfile",
    "Podfile",
    "Fastfile",
    "BUILD",
    "WORKSPACE",
    "LICENSE",
    "LICENCE",
    "COPYING",
    "NOTICE",
    "AUTHORS",
    "CONTRIBUTORS",
    "CHANGELOG",
    "README",
    "CODEOWNERS",
];
const GENERIC_TLDS: [&str; 24] = [
    "com", "net", "org", "io", "dev", "app", "ai", "co", "edu", "gov", "mil", "info", "biz", "xyz",
    "me", "tv", "gg", "chat", "cloud", "site", "online", "tech", "store", "link",
];
const COUNTRY_TLDS: [&str; 31] = [
    "uk", "de", "fr", "nl", "se", "no", "fi", "dk", "pl", "ch", "at", "be", "es", "it", "pt", "eu",
    "us", "ca", "au", "nz", "jp", "kr", "cn", "br", "ru", "mx", "ie", "cz", "tr", "sg", "hk",
];

fn is_match(regex: &Regex, text: &str) -> bool {
    regex.is_match(text).unwrap_or(false)
}

fn group(regex: &Regex, text: &str, index: usize) -> Option<String> {
    regex
        .captures(text)
        .ok()
        .flatten()
        .and_then(|caps| caps.get(index).map(|m| m.as_str().to_owned()))
}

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

fn has_scheme(text: &str) -> bool {
    group(&SCHEME, text, 1)
        .is_some_and(|rest| rest.starts_with("//") || !is_match(&POSITION_ONLY, &rest))
}

fn is_host_path(path: &str) -> bool {
    path.starts_with('/') || path.starts_with("~/")
}

fn extensionless(name: &str) -> bool {
    EXTENSIONLESS_FILES.contains(&name)
}

fn looks_like_host_file(path: &str, positioned: bool) -> bool {
    if path.starts_with("~/") || is_match(&POSIX_FILE_ROOTS, path) || positioned {
        return true;
    }
    let name = path.rsplit('/').next().unwrap_or(path);
    extensionless(name) || is_match(&FILE_EXTENSION, name.trim_end())
}

fn file_target(url: &str, root: &str) -> Option<String> {
    let trimmed = url.trim();
    if trimmed.is_empty() {
        return None;
    }
    let mut candidate = match trimmed.strip_prefix("file://") {
        Some(rest) => percent_decode(rest)?,
        None if has_scheme(trimmed) => return None,
        None => trimmed.to_owned(),
    };
    let mut positioned = false;
    if let Some(hash) = candidate.find('#') {
        positioned = is_match(&HASH_LINE, &candidate[hash + 1..]);
        candidate.truncate(hash);
    }
    if let Some(path) = group(&COLON_LINE, &candidate, 1).filter(|path| !path.is_empty()) {
        candidate = path;
        positioned = true;
    }
    if candidate.is_empty() || is_match(&ELIDED_SEGMENT, &candidate) {
        return None;
    }
    let base = if root.ends_with('/') {
        root.to_owned()
    } else {
        format!("{root}/")
    };
    if is_host_path(&candidate) && !candidate.starts_with(&base) {
        return (!candidate.starts_with("//") && looks_like_host_file(&candidate, positioned))
            .then_some(candidate);
    }
    let candidate = candidate
        .strip_prefix(&base)
        .or_else(|| candidate.strip_prefix("./"))
        .unwrap_or(&candidate)
        .replace('\\', "/");
    if candidate.is_empty()
        || candidate.starts_with('/')
        || candidate.split('/').any(|part| part == "..")
    {
        return None;
    }
    Some(candidate)
}

fn looks_like_hostname(segment: &str, positioned: bool) -> bool {
    if segment.starts_with('.') {
        return false;
    }
    let lowered = segment.to_lowercase();
    if lowered == "localhost" || is_match(&NUMERIC_DOTTED, segment) {
        return true;
    }
    let labels: Vec<&str> = lowered.split('.').collect();
    let Some(last) = labels.last().filter(|_| labels.len() >= 2) else {
        return false;
    };
    GENERIC_TLDS.contains(last) || (!positioned && COUNTRY_TLDS.contains(last))
}

fn spaced_host_file(text: &str) -> bool {
    let root = if text.starts_with("~/") {
        "~/"
    } else if text.starts_with('/') {
        "/"
    } else {
        return false;
    };
    let body = INLINE_POSITION
        .replace(&text[root.len()..], "")
        .into_owned();
    if !is_match(&SPACED_BODY, &body) {
        return false;
    }
    let first_space = body.find(' ').unwrap_or(body.len());
    let folders: Vec<&str> = body[..first_space].split('/').collect();
    if folders[..folders.len() - 1]
        .iter()
        .any(|folder| matches!(*folder, "bin" | "sbin"))
    {
        return false;
    }
    let space_in_folder = body[first_space..].contains('/');
    if !space_in_folder && root == "/" && !(body.starts_with("Users/") || body.starts_with("home/"))
    {
        return false;
    }
    if body.ends_with('/') {
        return true;
    }
    let name = body.rsplit('/').next().unwrap_or(&body);
    is_match(&FILE_EXTENSION, name) || extensionless(name)
}

fn inline_code_file_path(code: &str) -> Option<String> {
    let trimmed = code.trim();
    if trimmed.is_empty() || trimmed.contains(['`', '<', '>']) {
        return None;
    }
    if trimmed.contains(char::is_whitespace) && !spaced_host_file(trimmed) {
        return None;
    }
    let candidate = trimmed.replace('\\', "/");
    let positioned = is_match(&INLINE_POSITION, &candidate);
    let path = INLINE_POSITION.replace(&candidate, "").into_owned();
    if path.contains(['#', '?'])
        || (!positioned && !candidate.contains('/'))
        || is_match(&ELIDED_SEGMENT, &path)
        || is_match(&ROOT_ONLY, &path)
    {
        return None;
    }
    if is_match(&EXPLICIT_PATH, &candidate) {
        return Some(candidate);
    }
    let decoded = percent_decode(&path).unwrap_or_else(|| path.clone());
    if path.ends_with('/') || decoded.contains(['&', '\'', ',', '!', '#', '%', '?']) {
        return None;
    }
    if looks_like_hostname(path.split('/').next().unwrap_or(&path), positioned) {
        return None;
    }
    let name = path.rsplit('/').next().unwrap_or(&path);
    if is_match(&VERSION_SUFFIX, name) {
        return None;
    }
    if !is_match(&FILE_EXTENSION, name) {
        if !positioned {
            return extensionless(name).then_some(candidate);
        }
        if path.contains('/') && !is_match(&ANY_EXTENSION, name) && !extensionless(name) {
            return None;
        }
    }
    Some(candidate)
}

fn line_sources(line: &str, sources: &mut Vec<String>) {
    let spans: Vec<(usize, usize)> = CODE_SPAN
        .find_iter(line)
        .filter_map(Result::ok)
        .map(|span| (span.start(), span.end()))
        .collect();
    let inside = |at: usize| spans.iter().any(|(start, end)| at > *start && at < *end);
    let mut links: Vec<(usize, usize)> = Vec::new();
    let mut from = 0;
    while let Ok(Some(found)) = LINK.captures_from_pos(line, from) {
        let (Some(whole), Some(href)) = (found.get(0), found.get(2)) else {
            break;
        };
        if inside(whole.start()) || inside(whole.end()) {
            from = whole.start()
                + line[whole.start()..]
                    .chars()
                    .next()
                    .map_or(1, char::len_utf8);
            continue;
        }
        if !line[..whole.start()].ends_with('!') {
            sources.push(href.as_str().to_owned());
        }
        links.push((whole.start(), whole.end()));
        from = whole.end();
    }
    for (start, end) in spans {
        if links.iter().any(|(from, to)| start >= *from && end <= *to) {
            continue;
        }
        let code = line[start..end].trim_matches('`');
        sources.extend(inline_code_file_path(code));
    }
}

fn file_sources(markdown: &str) -> Vec<String> {
    let mut fence: Option<String> = None;
    let mut sources = Vec::new();
    for line in markdown.split('\n') {
        if let Some(marker) = group(&FENCE, line, 1) {
            fence = match fence {
                None => Some(marker),
                Some(open) if marker.starts_with(&open[..1]) && marker.len() >= open.len() => None,
                Some(open) => Some(open),
            };
            continue;
        }
        if fence.is_none() {
            line_sources(line, &mut sources);
        }
    }
    sources
}

fn absolute(target: &str, cwd: &str) -> String {
    match target.strip_prefix("~/") {
        Some(rest) => match group(&HOME, cwd, 0) {
            Some(home) => format!("{home}/{rest}"),
            None => target.to_owned(),
        },
        None if target.starts_with('/') => target.to_owned(),
        None => format!("{cwd}/{target}"),
    }
}

pub fn pills(final_text: &str, cwd: &str, world_files: &[String]) -> Vec<Pill> {
    let files: Vec<String> = world_files.iter().map(|file| absolute(file, cwd)).collect();
    let mut seen: Vec<String> = Vec::new();
    let mut pills = Vec::new();
    for source in file_sources(final_text) {
        if seen.contains(&source) {
            continue;
        }
        seen.push(source.clone());
        let Some(target) = file_target(&source, cwd) else {
            continue;
        };
        let path = absolute(&target, cwd);
        if !path.starts_with(&format!("{cwd}/")) && !is_match(&HOME, &path) {
            continue;
        }
        let works = files
            .iter()
            .any(|file| *file == path || file.starts_with(&format!("{path}/")));
        pills.push(Pill { source, works });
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
    fn host_paths_and_inline_code_are_pills_like_the_client() {
        let text = "[http.ts](cloud/http.ts), [queue.ts](/home/user/work/worker/src/queue.ts:2), `~/work/worker/src/queue.ts`, `src/api.ts`, `npm test`, [docs](https://example.com), [sys](/usr/bin/node), ![shot](/home/user/a.png), `[x](z.ts)`\n```\n[x](y.ts)\n```";
        let found = pills(text, CWD, &files());
        assert_eq!(
            found,
            [
                Pill {
                    source: "cloud/http.ts".into(),
                    works: false
                },
                Pill {
                    source: "/home/user/work/worker/src/queue.ts:2".into(),
                    works: true
                },
                Pill {
                    source: "~/work/worker/src/queue.ts".into(),
                    works: true
                },
                Pill {
                    source: "src/api.ts".into(),
                    works: false
                },
            ]
        );
    }

    #[test]
    fn a_link_with_a_code_label_is_one_pill() {
        let found = pills(
            "[`http.ts`](packages/server/src/cloud/http.ts) and [`a.rs`](https://example.com/a.rs)",
            CWD,
            &files(),
        );
        assert_eq!(
            found,
            [Pill {
                source: "packages/server/src/cloud/http.ts".into(),
                works: true
            }]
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
