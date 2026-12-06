mod check;
mod model;
mod render;

use std::fs;
use std::path::{Path, PathBuf};
use std::time::{SystemTime, UNIX_EPOCH};

use anyhow::{Context, Result, bail};
use serde::Serialize;

use model::{Revision, State, Status, StatusFile};

const PLACEHOLDER: &str = "（待填写：";
const USAGE: &str = "usage: cargo xtask roadmap [write | check | status <item> <todo|doing|done|blocked|dropped> [--pr <url>] [--commit <sha>] [--note <text>] | fork \"<title>\" | adopt]";

struct Paths {
    revisions: PathBuf,
    status: PathBuf,
    page: PathBuf,
    doc: PathBuf,
}

impl Paths {
    fn new(root: &Path) -> Self {
        let dir = root.join("docs/roadmap");
        Paths {
            revisions: dir.join("revisions"),
            status: dir.join("status.toml"),
            page: dir.join("index.html"),
            doc: root.join("docs/ROADMAP.md"),
        }
    }

    fn revision(&self, number: u32) -> PathBuf {
        self.revisions.join(format!("r{number}.toml"))
    }
}

fn today() -> String {
    let days = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_or(0, |elapsed| (elapsed.as_secs() / 86_400) as i64);
    let (y, m, d) = render::civil_from_days(days);
    format!("{y:04}-{m:02}-{d:02}")
}

fn load_revisions(paths: &Paths) -> Result<Vec<Revision>> {
    let mut numbered = Vec::new();
    let entries = fs::read_dir(&paths.revisions)
        .with_context(|| format!("reading {}", paths.revisions.display()))?;
    for entry in entries {
        let path = entry?.path();
        let Some(number) = path
            .file_name()
            .and_then(|name| name.to_str())
            .and_then(|name| name.strip_prefix('r'))
            .and_then(|name| name.strip_suffix(".toml"))
            .and_then(|number| number.parse::<u32>().ok())
        else {
            continue;
        };
        numbered.push((number, path));
    }
    numbered.sort();
    numbered
        .into_iter()
        .map(|(_, path)| {
            let source =
                fs::read_to_string(&path).with_context(|| format!("reading {}", path.display()))?;
            toml::from_str(&source).with_context(|| format!("parsing {}", path.display()))
        })
        .collect()
}

fn load_status(paths: &Paths) -> Result<StatusFile> {
    if !paths.status.exists() {
        return Ok(StatusFile::default());
    }
    let source = fs::read_to_string(&paths.status)
        .with_context(|| format!("reading {}", paths.status.display()))?;
    toml::from_str(&source).with_context(|| format!("parsing {}", paths.status.display()))
}

struct Outputs {
    page: String,
    doc: String,
}

fn outputs(paths: &Paths, revisions: &[Revision], status: &StatusFile) -> Result<Outputs> {
    let document = fs::read_to_string(&paths.doc)
        .with_context(|| format!("reading {}", paths.doc.display()))?;
    let block = render::markdown(revisions, status);
    let Some(doc) = render::splice(&document, &block) else {
        bail!(
            "{} needs the lines `{}` and `{}` where the generated section goes",
            paths.doc.display(),
            render::BEGIN,
            render::END
        );
    };
    Ok(Outputs {
        page: render::page(revisions, status),
        doc,
    })
}

fn validated(paths: &Paths) -> Result<Option<(Vec<Revision>, StatusFile)>> {
    let revisions = load_revisions(paths)?;
    let status = load_status(paths)?;
    let problems = check::check(&revisions, &status);
    if problems.is_empty() {
        return Ok(Some((revisions, status)));
    }
    for problem in problems {
        eprintln!("roadmap: {problem}");
    }
    Ok(None)
}

fn write(paths: &Paths) -> Result<bool> {
    let Some((revisions, status)) = validated(paths)? else {
        return Ok(false);
    };
    let out = outputs(paths, &revisions, &status)?;
    fs::write(&paths.page, out.page)?;
    fs::write(&paths.doc, out.doc)?;
    let latest = &revisions[revisions.len() - 1];
    println!(
        "roadmap: wrote docs/roadmap/index.html and docs/ROADMAP.md from r{}",
        latest.revision
    );
    Ok(true)
}

pub fn check_step(root: &Path) -> Result<bool> {
    let paths = Paths::new(root);
    let Some((revisions, status)) = validated(&paths)? else {
        return Ok(false);
    };
    let out = outputs(&paths, &revisions, &status)?;
    let mut fresh = true;
    for (path, expected) in [(&paths.page, &out.page), (&paths.doc, &out.doc)] {
        if fs::read_to_string(path).ok().as_ref() != Some(expected) {
            eprintln!(
                "roadmap: {} is stale; run `cargo xtask roadmap`",
                path.strip_prefix(root).unwrap_or(path).display()
            );
            fresh = false;
        }
    }
    if fresh {
        println!("roadmap: ok");
    }
    Ok(fresh)
}

fn set_status(paths: &Paths, mut args: impl Iterator<Item = String>) -> Result<bool> {
    let (Some(id), Some(state)) = (args.next(), args.next()) else {
        bail!("{USAGE}");
    };
    let Some(state) = Status::parse(&state) else {
        bail!("unknown status `{state}`; {USAGE}");
    };
    let mut status = load_status(paths)?;
    let mut entry = status.items.remove(&id).unwrap_or_default();
    entry.status = state;
    entry.date = Some(today());
    while let Some(flag) = args.next() {
        let value = args
            .next()
            .with_context(|| format!("`{flag}` needs a value"))?;
        match flag.as_str() {
            "--pr" => entry.pr = Some(value),
            "--commit" => entry.commit = Some(value),
            "--note" => entry.note = Some(value),
            _ => bail!("unknown flag `{flag}`; {USAGE}"),
        }
    }
    let bare = entry.pr.is_none() && entry.commit.is_none() && entry.note.is_none();
    if state != Status::Todo || !bare {
        status.items.insert(id, entry);
    }
    let revisions = load_revisions(paths)?;
    let problems = check::check(&revisions, &status);
    if !problems.is_empty() {
        for problem in problems {
            eprintln!("roadmap: {problem}");
        }
        return Ok(false);
    }
    fs::write(&paths.status, toml::to_string(&status)?)?;
    write(paths)
}

#[derive(Serialize)]
struct Header<'a> {
    revision: u32,
    title: &'a str,
    date: &'a str,
    state: State,
    parent: u32,
    summary: &'a str,
    window_start: &'a str,
    window_weeks: u32,
    next: &'a [String],
}

fn split_header(source: &str) -> (&str, &str) {
    let mut offset = 0;
    for line in source.split_inclusive('\n') {
        let mut chars = line.chars();
        if chars.next() == Some('[') && chars.next().is_some_and(|c| c == '[' || c.is_alphabetic())
        {
            return source.split_at(offset);
        }
        offset += line.len();
    }
    (source, "")
}

fn without_changes(body: &str) -> String {
    let mut out = String::new();
    let mut skipping = false;
    for line in body.split_inclusive('\n') {
        if line.trim_end() == "[[changes]]" {
            skipping = true;
            continue;
        }
        if skipping && line.starts_with('[') {
            skipping = false;
        }
        if !skipping {
            out.push_str(line);
        }
    }
    out
}

fn fork(paths: &Paths, mut args: impl Iterator<Item = String>) -> Result<bool> {
    let Some(title) = args.next() else {
        bail!("{USAGE}");
    };
    let Some((revisions, _)) = validated(paths)? else {
        return Ok(false);
    };
    let latest = &revisions[revisions.len() - 1];
    if latest.state == State::Draft {
        bail!(
            "r{} is still a draft; keep editing it, or run `cargo xtask roadmap adopt` before forking again",
            latest.revision
        );
    }
    let source = fs::read_to_string(paths.revision(latest.revision))?;
    let (_, body) = split_header(&source);
    let date = today();
    let summary = format!(
        "{PLACEHOLDER}相对 r{} 调整了什么、为什么）",
        latest.revision
    );
    let header = toml::to_string(&Header {
        revision: latest.revision + 1,
        title: &title,
        date: &date,
        state: State::Draft,
        parent: latest.revision,
        summary: &summary,
        window_start: &latest.window_start,
        window_weeks: latest.window_weeks,
        next: &latest.next,
    })?;
    let target = paths.revision(latest.revision + 1);
    fs::write(&target, format!("{header}\n{}", without_changes(body)))?;
    println!(
        "roadmap: forked r{} into {}; edit it, record every adjustment in `[[changes]]`, then ask the owner to run `cargo xtask roadmap adopt`",
        latest.revision,
        target.display()
    );
    write(paths)
}

fn adopt(paths: &Paths) -> Result<bool> {
    let Some((revisions, _)) = validated(paths)? else {
        return Ok(false);
    };
    let latest = &revisions[revisions.len() - 1];
    if latest.state == State::Adopted {
        bail!("r{} is already adopted", latest.revision);
    }
    if latest.summary.starts_with(PLACEHOLDER) || latest.changes.is_empty() {
        bail!(
            "r{} still needs a real `summary` and at least one `[[changes]]` entry before adoption",
            latest.revision
        );
    }
    let path = paths.revision(latest.revision);
    let source = fs::read_to_string(&path)?;
    let (header, body) = split_header(&source);
    let seal = check::seal(latest);
    let mut rewritten = String::new();
    for line in header.split_inclusive('\n') {
        if line.starts_with("state = ") {
            rewritten.push_str("state = \"adopted\"\n");
            rewritten.push_str(&format!("seal = \"{seal}\"\n"));
        } else {
            rewritten.push_str(line);
        }
    }
    fs::write(&path, format!("{rewritten}{body}"))?;
    println!("roadmap: adopted and sealed r{}", latest.revision);
    write(paths)
}

pub fn run(root: &Path, mut args: impl Iterator<Item = String>) -> Result<bool> {
    let paths = Paths::new(root);
    match args.next().as_deref() {
        None | Some("write") => write(&paths),
        Some("check") => check_step(root),
        Some("status") => set_status(&paths, args),
        Some("fork") => fork(&paths, args),
        Some("adopt") => adopt(&paths),
        Some(other) => bail!("unknown roadmap command `{other}`; {USAGE}"),
    }
}

#[cfg(test)]
mod tests {
    use super::model::{Change, ChangeKind, Effort, Entry, Item, Milestone, Track};
    use super::*;

    fn base() -> Revision {
        Revision {
            revision: 1,
            title: "基线".into(),
            date: "2026-12-01".into(),
            state: State::Adopted,
            parent: None,
            seal: None,
            summary: "第一版".into(),
            window_start: "2026-12-01".into(),
            window_weeks: 12,
            next: vec!["M1.1".into()],
            changes: vec![],
            blocks: vec![],
            tracks: vec![
                Track {
                    id: "critical".into(),
                    name: "关键路径".into(),
                },
                Track {
                    id: "later".into(),
                    name: "窗口之后".into(),
                },
            ],
            gates: vec![],
            milestones: vec![Milestone {
                id: "M1".into(),
                name: "里程碑".into(),
                track: "critical".into(),
                weeks: Some([1, 2]),
                depends: vec![],
                goal: "目标".into(),
                result: "结果".into(),
                notes: String::new(),
                items: vec![Item {
                    id: "M1.1".into(),
                    title: "条目".into(),
                    detail: "细节".into(),
                    effort: Effort::S,
                    layers: vec!["D".into()],
                    done: None,
                }],
            }],
        }
    }

    fn sealed(mut revision: Revision) -> Revision {
        revision.seal = Some(check::seal(&revision));
        revision
    }

    #[test]
    fn sealed_baseline_passes() {
        assert!(check::check(&[sealed(base())], &StatusFile::default()).is_empty());
    }

    #[test]
    fn editing_an_adopted_revision_breaks_its_seal() {
        let mut edited = sealed(base());
        edited.milestones[0].goal = "改过的目标".into();
        let problems = check::check(&[edited], &StatusFile::default());
        assert!(problems[0].contains("sealed"), "{problems:?}");
    }

    #[test]
    fn fork_must_explain_structural_changes() {
        let parent = sealed(base());
        let mut child = base();
        child.revision = 2;
        child.parent = Some(1);
        child.state = State::Draft;
        child.milestones[0].weeks = Some([3, 4]);
        let problems = check::check(&[parent.clone(), child.clone()], &StatusFile::default());
        assert!(
            problems.iter().any(|p| p.contains("`M1` differs")),
            "{problems:?}"
        );
        child.changes.push(Change {
            kind: ChangeKind::Moved,
            target: "M1".into(),
            why: "推迟两周".into(),
        });
        assert!(check::check(&[parent, child], &StatusFile::default()).is_empty());
    }

    #[test]
    fn done_needs_evidence_and_known_items() {
        let mut status = StatusFile::default();
        status.items.insert(
            "M1.1".into(),
            Entry {
                status: Status::Done,
                ..Entry::default()
            },
        );
        status.items.insert(
            "M9.9".into(),
            Entry {
                status: Status::Doing,
                ..Entry::default()
            },
        );
        let problems = check::check(&[sealed(base())], &status);
        assert!(
            problems.iter().any(|p| p.contains("needs evidence")),
            "{problems:?}"
        );
        assert!(
            problems.iter().any(|p| p.contains("no such item")),
            "{problems:?}"
        );
    }

    #[test]
    fn blocks_name_known_items_once_and_known_prerequisites() {
        use super::model::Block;
        let mut revision = sealed(base());
        revision.blocks = vec![Block {
            id: "B1".into(),
            name: "块".into(),
            goal: "范围".into(),
            items: vec!["M1.1".into()],
            after: vec![],
        }];
        revision.seal = Some(check::seal(&revision));
        assert!(check::check(&[revision.clone()], &StatusFile::default()).is_empty());
        revision.blocks.push(Block {
            id: "B2".into(),
            name: "重复".into(),
            goal: "范围".into(),
            items: vec!["M1.1".into(), "M1.9".into()],
            after: vec!["B9".into()],
        });
        revision.seal = Some(check::seal(&revision));
        let problems = check::check(&[revision], &StatusFile::default());
        for needle in [
            "more than one block",
            "unknown item `M1.9`",
            "unknown block or item `B9`",
        ] {
            assert!(
                problems.iter().any(|p| p.contains(needle)),
                "{needle}: {problems:?}"
            );
        }
    }

    #[test]
    fn fork_text_drops_old_changes_and_keeps_body() {
        let source = "revision = 2\nstate = \"adopted\"\n\n[[changes]]\nkind = \"moved\"\ntarget = \"M1\"\nwhy = \"x\"\n\n[[tracks]]\nid = \"critical\"\n";
        let (header, body) = split_header(source);
        assert!(header.contains("revision = 2"));
        assert_eq!(without_changes(body), "[[tracks]]\nid = \"critical\"\n");
    }

    #[test]
    fn civil_dates_round_trip() {
        let days = render::days_from_civil("2027-02-22").unwrap_or_default();
        assert_eq!(render::civil_from_days(days), (2027, 2, 22));
        assert_eq!(render::civil_from_days(days - 83), (2026, 12, 1));
    }
}
