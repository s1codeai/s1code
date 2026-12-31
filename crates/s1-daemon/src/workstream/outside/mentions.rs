use std::collections::BTreeMap;
use std::path::Path;
use std::sync::LazyLock;

use regex::Regex;
use s1_protocol::workstream::watch::repository_name;

use crate::git::Git;
use crate::workstream::memory;
use crate::workstream::model::cut;

const COMMITS: usize = 500;
const DOCS: usize = 60;
const DOC_BYTES: u64 = 256 * 1024;
const LINES_KEPT: usize = 4;
const LINE_CHARS: usize = 240;

static ADDRESS: LazyLock<Regex> = LazyLock::new(|| {
    pattern(
        r"github\.com[/:]([A-Za-z0-9][A-Za-z0-9-]*)/([A-Za-z0-9_.-]+)(?:/(?:issues|pull|discussions)/([0-9]{1,7}))?",
    )
});
static SHORT: LazyLock<Regex> =
    LazyLock::new(|| pattern(r"\b([A-Za-z0-9][A-Za-z0-9-]*)/([A-Za-z0-9_.-]+)#([0-9]{1,7})\b"));
static QUOTED: LazyLock<Regex> =
    LazyLock::new(|| pattern(r"`([A-Za-z0-9][A-Za-z0-9-]*)/([A-Za-z0-9_.-]+)`"));
static NAMED: LazyLock<Regex> =
    LazyLock::new(|| pattern(r"(?:^|[^/A-Za-z0-9_.-])([A-Za-z][A-Za-z0-9_.-]*)#([0-9]{1,7})\b"));

const REFERENCE: &str = r"github\.com/[A-Za-z0-9-]+/[A-Za-z0-9_.-]+/(issues|pull)/[0-9]+|[A-Za-z0-9-]+/[A-Za-z0-9_.-]+#[0-9]+";
const CODE: [&str; 8] = [
    ".",
    ":!*.md",
    ":!*.lock",
    ":!*lock.json",
    ":!*.svg",
    ":!*.snap",
    ":!*vendor/*",
    ":!*node_modules/*",
];

fn pattern(text: &str) -> Regex {
    Regex::new(text).expect("the pattern is a constant")
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub(super) struct Mention {
    pub place: String,
    pub text: String,
}

pub(super) type Reference = (String, u64);

#[derive(Debug, Default)]
pub(super) struct Mentions {
    pub repositories: Vec<(String, Vec<Mention>)>,
    pub references: Vec<(Reference, Vec<Mention>)>,
}

struct Text {
    place: String,
    text: String,
    prose: bool,
}

#[derive(Default)]
struct Counted {
    name: String,
    times: usize,
    lines: Vec<Mention>,
}

impl Counted {
    fn add(&mut self, name: &str, place: &str, line: &str) {
        if self.times == 0 {
            name.clone_into(&mut self.name);
        }
        self.times += 1;
        let mention = Mention {
            place: place.to_owned(),
            text: cut(line.trim(), LINE_CHARS).to_owned(),
        };
        if self.lines.len() < LINES_KEPT && !self.lines.contains(&mention) {
            self.lines.push(mention);
        }
    }
}

fn collect(texts: &[Text], own: Option<&str>, is_path: impl Fn(&str) -> bool) -> Mentions {
    let mut repositories: BTreeMap<String, Counted> = BTreeMap::new();
    let mut references: BTreeMap<(String, u64), Counted> = BTreeMap::new();
    let foreign = |owner: &str, name: &str| {
        repository_name(&format!("{owner}/{}", name.trim_end_matches('.')))
            .filter(|full| !own.is_some_and(|own| own.eq_ignore_ascii_case(full)))
    };
    let mut note = |full: &str, number: Option<&str>, place: &str, line: &str| {
        let key = full.to_ascii_lowercase();
        repositories
            .entry(key.clone())
            .or_default()
            .add(full, place, line);
        if let Some(number) = number.and_then(|number| number.parse().ok()) {
            references
                .entry((key, number))
                .or_default()
                .add(full, place, line);
        }
    };
    for text in texts {
        for line in text.text.lines() {
            for found in ADDRESS.captures_iter(line).chain(SHORT.captures_iter(line)) {
                if let Some(full) = foreign(&found[1], &found[2]) {
                    note(&full, found.get(3).map(|n| n.as_str()), &text.place, line);
                }
            }
            for found in QUOTED.captures_iter(line).filter(|_| text.prose) {
                if !is_path(&found[1])
                    && let Some(full) = foreign(&found[1], &found[2])
                {
                    note(&full, None, &text.place, line);
                }
            }
        }
    }
    let known: BTreeMap<String, Option<String>> =
        repositories
            .values()
            .fold(BTreeMap::new(), |mut known, counted| {
                if let Some((_, name)) = counted.name.split_once('/') {
                    known
                        .entry(name.to_ascii_lowercase())
                        .and_modify(|full| *full = None)
                        .or_insert_with(|| Some(counted.name.clone()));
                }
                known
            });
    for text in texts {
        for line in text.text.lines() {
            for found in NAMED.captures_iter(line) {
                if let (Some(Some(full)), Ok(number)) =
                    (known.get(&found[1].to_ascii_lowercase()), found[2].parse())
                {
                    references
                        .entry((full.to_ascii_lowercase(), number))
                        .or_default()
                        .add(full, &text.place, line);
                }
            }
        }
    }
    Mentions {
        repositories: ranked(repositories.into_values(), |counted| counted.name.clone()),
        references: ranked(
            references
                .into_iter()
                .map(|((_, number), counted)| Counted {
                    name: format!("{}#{number}", counted.name),
                    ..counted
                }),
            |counted| counted.name.clone(),
        )
        .into_iter()
        .filter_map(|(name, lines)| {
            let (name, number) = name.rsplit_once('#')?;
            Some(((name.to_owned(), number.parse().ok()?), lines))
        })
        .collect(),
    }
}

fn ranked<T>(
    counted: impl Iterator<Item = Counted>,
    name: impl Fn(&Counted) -> T,
) -> Vec<(T, Vec<Mention>)> {
    let mut counted: Vec<Counted> = counted.collect();
    counted.sort_by_key(|counted| std::cmp::Reverse(counted.times));
    counted
        .into_iter()
        .map(|counted| (name(&counted), counted.lines))
        .collect()
}

fn worth_reading(path: &str) -> bool {
    let lower = path.to_ascii_lowercase();
    let name = lower.rsplit('/').next().unwrap_or(&lower);
    lower.ends_with(".md")
        && path.matches('/').count() <= 3
        && !name.starts_with("changelog")
        && !name.starts_with("license")
        && !["vendor/", "node_modules/", "third_party/", "fixtures/"]
            .iter()
            .any(|part| lower.contains(part))
}

async fn docs(git: &Git, root: &Path) -> Vec<Text> {
    let mut paths: Vec<String> = git
        .listed_files()
        .await
        .unwrap_or_default()
        .into_iter()
        .filter(|path| worth_reading(path))
        .collect();
    paths.sort_by_key(|path| (path.matches('/').count(), path.clone()));
    paths.truncate(DOCS);
    paths
        .into_iter()
        .filter_map(|path| {
            let file = root.join(&path);
            let small = std::fs::metadata(&file).is_ok_and(|meta| meta.len() <= DOC_BYTES);
            Some(Text {
                text: std::fs::read_to_string(file).ok().filter(|_| small)?,
                place: path,
                prose: true,
            })
        })
        .collect()
}

fn memory_texts(index: &str) -> Vec<Text> {
    memory::lines(index)
        .map(|line| Text {
            place: "MEMORY.md".into(),
            text: line.text.to_owned(),
            prose: true,
        })
        .collect()
}

async fn commits(git: &Git, since: Option<&str>) -> Vec<Text> {
    git.recent_commits(COMMITS, since)
        .await
        .into_iter()
        .map(|commit| Text {
            place: format!("{} {}", commit.short, commit.day),
            text: commit.text,
            prose: false,
        })
        .collect()
}

pub(super) async fn everywhere(
    git: &Git,
    root: &Path,
    own: Option<&str>,
    brief: &str,
    index: &str,
) -> Mentions {
    let mut texts = vec![Text {
        place: "AGENTS.md".into(),
        text: brief.to_owned(),
        prose: true,
    }];
    texts.extend(memory_texts(index));
    texts.extend(docs(git, root).await);
    texts.extend(
        git.lines_matching(REFERENCE, &CODE)
            .await
            .into_iter()
            .map(|found| Text {
                place: format!("{}:{}", found.path, found.line),
                text: found.text,
                prose: false,
            }),
    );
    texts.extend(commits(git, None).await);
    collect(&texts, own, |first| root.join(first).exists())
}

pub(super) async fn lately(
    git: &Git,
    root: &Path,
    own: Option<&str>,
    index: &str,
    since: &str,
) -> Mentions {
    let fresh: Vec<&str> = index
        .lines()
        .filter(|line| {
            memory::read(line)
                .and_then(|line| line.mark)
                .is_some_and(|mark| mark.day >= since)
        })
        .collect();
    let mut texts = memory_texts(&fresh.join("\n"));
    texts.extend(commits(git, Some(since)).await);
    collect(&texts, own, |first| root.join(first).exists())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn text(place: &str, text: &str, prose: bool) -> Text {
        Text {
            place: place.into(),
            text: text.into(),
            prose,
        }
    }

    #[test]
    fn repositories_and_issues_are_found_wherever_the_project_writes_them() {
        let texts = [
            text(
                "AGENTS.md",
                "参考（`acme/widgets`），见 `docs/guides` 和 https://github.com/acme/shell.\nOurs: https://github.com/s1/app/issues/3",
                true,
            ),
            text(
                "app/list.tsx:8",
                "until https://github.com/acme/shell/issues/7322 ships",
                false,
            ),
            text(
                "3ab12cd 2026-12-01",
                "Work around shell#7322\nCloses #12, `src/main`",
                false,
            ),
        ];
        let found = collect(&texts, Some("S1/App"), |first| first == "docs");
        let names: Vec<_> = found
            .repositories
            .iter()
            .map(|(name, _)| name.as_str())
            .collect();
        assert_eq!(names, ["acme/shell", "acme/widgets"]);
        let [((repository, number), lines)] = &found.references[..] else {
            panic!("one reference, got {:?}", found.references);
        };
        assert_eq!((repository.as_str(), *number), ("acme/shell", 7322));
        let places: Vec<_> = lines.iter().map(|line| line.place.as_str()).collect();
        assert_eq!(places, ["app/list.tsx:8", "3ab12cd 2026-12-01"]);
    }

    #[test]
    fn a_name_two_repositories_share_points_nowhere() {
        let texts = [text(
            "README.md",
            "https://github.com/a/shell https://github.com/b/shell shell#4",
            true,
        )];
        let found = collect(&texts, None, |_| false);
        assert_eq!(found.repositories.len(), 2);
        assert!(found.references.is_empty());
    }

    #[test]
    fn long_lists_of_foreign_text_are_not_read() {
        for (path, read) in [
            ("README.md", true),
            ("docs/a/b/c.md", true),
            ("docs/a/b/c/d.md", false),
            ("CHANGELOG.md", false),
            ("app/node_modules/x/README.md", false),
            ("src/main.rs", false),
        ] {
            assert_eq!(worth_reading(path), read, "{path}");
        }
    }
}
