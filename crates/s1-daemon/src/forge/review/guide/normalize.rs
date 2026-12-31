use s1_protocol::pull_request::tools::ReviewLineSide;
use s1_protocol::review::PullRequestFile;
use s1_protocol::review_guide::{GuideExcerpt, GuideFailure, GuideFile, GuideStop};
use serde_json::Value;
use std::collections::{BTreeMap, HashMap, HashSet};

type Lines<'a> = BTreeMap<u32, &'a str>;

#[derive(Default)]
struct Change<'a> {
    added: Lines<'a>,
    removed: Lines<'a>,
}

fn starts(header: &str) -> Option<(u32, u32)> {
    let (old, new) = header
        .strip_prefix("@@ -")?
        .split_once(" @@")?
        .0
        .split_once(" +")?;
    let start = |range: &str| range.split(',').next()?.parse::<u32>().ok();
    Some((start(old)?, start(new)?))
}

impl<'a> Change<'a> {
    fn parse(patch: &'a str) -> Self {
        let mut change = Self::default();
        let mut position = None;
        for line in patch.lines() {
            if line.starts_with("@@") {
                position = starts(line);
                continue;
            }
            let Some((old, new)) = &mut position else {
                continue;
            };
            if let Some(text) = line.strip_prefix('-') {
                change.removed.insert(*old, text);
                *old = old.saturating_add(1);
            } else if let Some(text) = line.strip_prefix('+') {
                change.added.insert(*new, text);
                *new = new.saturating_add(1);
            } else if line.starts_with(' ') {
                *old = old.saturating_add(1);
                *new = new.saturating_add(1);
            }
        }
        change
    }

    fn lines(&self, side: ReviewLineSide) -> &Lines<'a> {
        match side {
            ReviewLineSide::New => &self.added,
            ReviewLineSide::Old => &self.removed,
        }
    }

    fn clamp(&self, mut excerpt: GuideExcerpt, out: &mut Vec<GuideExcerpt>) {
        if excerpt.start > excerpt.end {
            std::mem::swap(&mut excerpt.start, &mut excerpt.end);
        }
        excerpt.lines.clear();
        let mut lines = self
            .lines(excerpt.side)
            .range(excerpt.start..=excerpt.end)
            .peekable();
        while let Some((&line, _)) = lines.next() {
            excerpt.start = line;
            excerpt.end = line;
            while lines
                .next_if(|(n, _)| **n == excerpt.end.saturating_add(1))
                .is_some()
            {
                excerpt.end += 1;
            }
            merge(out, excerpt.clone());
            excerpt.caption.clear();
        }
    }
}

fn merge(out: &mut Vec<GuideExcerpt>, mut next: GuideExcerpt) {
    let mut insertion = out.len();
    let mut kept = 0;
    let mut caption = None;
    out.retain(|prev| {
        if prev.side != next.side
            || prev.path != next.path
            || prev.end.saturating_add(1) < next.start
            || next.end.saturating_add(1) < prev.start
        {
            kept += 1;
            return true;
        }
        insertion = insertion.min(kept);
        if caption.is_none() && !prev.caption.is_empty() {
            caption = Some(prev.caption.clone());
        }
        next.start = next.start.min(prev.start);
        next.end = next.end.max(prev.end);
        false
    });
    if let Some(caption) = caption {
        next.caption = caption;
    }
    out.insert(insertion, next);
}

pub(super) fn normalize(
    mut output: Value,
    files: &[PullRequestFile],
) -> Result<Vec<GuideStop>, GuideFailure> {
    let mut stops: Vec<GuideStop> = serde_json::from_value(
        output
            .get_mut("stops")
            .ok_or(GuideFailure::InvalidGuide)?
            .take(),
    )
    .map_err(|_| GuideFailure::InvalidGuide)?;
    let changed: HashMap<_, _> = files
        .iter()
        .map(|file| (file.path.as_str(), file.patch.as_deref()))
        .collect();
    let mut parsed = HashMap::new();
    let mut placed = HashSet::new();
    stops.retain(|s| !s.title.trim().is_empty());
    if stops.is_empty() && !files.is_empty() {
        return Err(GuideFailure::InvalidGuide);
    }
    for stop in &mut stops {
        stop.other_files = false;
        stop.attention = stop.attention.take().filter(|a| !a.note.trim().is_empty());
        stop.questions.retain(|q| !q.trim().is_empty());
        for excerpt in std::mem::take(&mut stop.excerpts) {
            let Some((&path, Some(patch))) = changed.get_key_value(excerpt.path.as_str()) else {
                continue;
            };
            parsed
                .entry(path)
                .or_insert_with(|| Change::parse(patch))
                .clamp(excerpt, &mut stop.excerpts);
        }
        for excerpt in &mut stop.excerpts {
            placed.insert(excerpt.path.clone());
            excerpt.end = excerpt.end.min(excerpt.start.saturating_add(24));
            excerpt.lines = parsed[excerpt.path.as_str()]
                .lines(excerpt.side)
                .range(excerpt.start..=excerpt.end)
                .map(|(_, text)| text.to_string())
                .collect();
        }
        stop.notes.retain(|note| {
            !note.title.trim().is_empty()
                && stop
                    .excerpts
                    .iter()
                    .any(|e| e.path == note.path && (e.start..=e.end).contains(&note.line))
        });
    }
    for stop in &mut stops {
        stop.files.retain_mut(|file| {
            file.note = file.note.take().filter(|s| !s.trim().is_empty());
            changed.contains_key(file.path.as_str()) && placed.insert(file.path.clone())
        });
    }
    let others: Vec<_> = files
        .iter()
        .filter(|f| !placed.contains(&f.path))
        .map(|f| GuideFile {
            path: f.path.clone(),
            note: None,
        })
        .collect();
    if !others.is_empty() {
        stops.push(GuideStop {
            other_files: true,
            files: others,
            ..Default::default()
        });
    }
    Ok(stops)
}
#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn caps_excerpts_before_filtering_notes_and_rejects_invalid_model_output() {
        let patch = format!("@@ -0,0 +1,40 @@\n{}", "+added\n".repeat(40));
        let files = [PullRequestFile {
            path: "f".into(),
            patch: Some(patch),
            previous_path: None,
            status: "added".into(),
            additions: 40,
            deletions: 0,
        }];
        let raw = json!({"stops":[{
            "title":"Start", "summary":"", "questions":[], "files":[],
            "excerpts":[{"path":"f","side":"new","start":2,"end":99,"caption":""}],
            "notes":[{"path":"f","line":26,"title":"keep","body":""},
                     {"path":"f","line":27,"title":"drop","body":""}]
        }]});
        let stops = normalize(raw, &files).unwrap();
        assert_eq!(stops[0].excerpts[0].end, 26);
        assert_eq!(stops[0].notes.len(), 1);
        assert_eq!(stops[0].notes[0].title, "keep");
        assert_eq!(
            normalize(json!(null), &files),
            Err(GuideFailure::InvalidGuide)
        );
    }

    #[test]
    fn clamps_to_changed_lines_splits_gaps_and_keeps_uncovered_files() {
        let file = |path: &str, patch: Option<String>| PullRequestFile {
            path: path.into(),
            patch,
            previous_path: Some("old name".into()),
            status: "renamed".into(),
            additions: 4,
            deletions: 1,
        };
        let files = [
            file("a b",Some("@@ -4,3 +5,6 @@\n--- source\n+++ source\n+two\n+three\n context\n+four\n tail\n".into())),
            file("logo",None)
        ];
        let raw = json!({"stops":[{
            "title":"Start", "summary":"", "questions":[" ","Why?"],
            "excerpts":[
                {"path":"a b","side":"new","start":5,"end":5,"caption":"first"},
                {"path":"a b","side":"new","start":12,"end":7,"caption":"second"},
                {"path":"a b","side":"new","start":6,"end":6,"caption":"bridge"},
                {"path":"a b","side":"old","start":3,"end":5,"caption":"removed"},
                {"path":"missing","side":"new","start":1,"end":2,"caption":"invalid"}
            ],"notes":[{"path":"a b","line":8,"title":"context","body":""}],
            "files":[{"path":"a b"},{"path":"missing"}]
        }]});
        let stops = normalize(raw, &files).unwrap();
        assert_eq!(stops[0].questions, ["Why?"]);
        assert!(stops[0].notes.is_empty() && stops[0].files.is_empty());
        let excerpts = &stops[0].excerpts;
        assert_eq!(excerpts.len(), 3);
        assert_eq!(excerpts[0].lines, ["++ source", "two", "three"]);
        assert_eq!(excerpts[0].caption, "first");
        assert_eq!(excerpts[1].lines, ["four"]);
        assert_eq!(excerpts[1].caption, "");
        assert_eq!(excerpts[2].lines, ["-- source"]);
        assert!(stops[1].other_files);
        assert_eq!(stops[1].files[0].path, "logo");
    }
}
