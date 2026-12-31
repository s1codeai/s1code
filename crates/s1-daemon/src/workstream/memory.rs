use s1_protocol::workstream::folder::{INDEX_BYTES, INDEX_LINES};

pub(crate) const HEADER: &str = "# Memory\n";
pub(crate) const YOU: &str = "you";
pub(crate) const VOTES: &str = "votes";

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Refused {
    Full,
    Missing,
    Ambiguous,
    Changed,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) struct Mark<'a> {
    pub day: &'a str,
    pub from: &'a str,
    pub topic: Option<&'a str>,
}

fn entry(text: &str, mark: &Mark<'_>) -> String {
    let link = mark
        .topic
        .map(|topic| format!(" → [{topic}](<{topic}>)"))
        .unwrap_or_default();
    format!("- {text} ({}, {}){link}", mark.day, mark.from)
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) struct Line<'a> {
    pub text: &'a str,
    pub mark: Option<Mark<'a>>,
}

impl Line<'_> {
    pub(crate) fn learned(&self) -> bool {
        self.mark.is_some_and(|mark| mark.from == VOTES)
    }

    pub(crate) fn may_be_tidied(&self) -> bool {
        self.mark
            .is_some_and(|mark| mark.from != YOU && mark.from != VOTES)
    }
}

pub(crate) fn read(line: &str) -> Option<Line<'_>> {
    let whole = line.trim().strip_prefix("- ")?.trim();
    let (said, topic) = match whole.rsplit_once(" → [") {
        Some((said, link)) => (said, link.split_once("](<").map(|(name, _)| name)),
        None => (whole, None),
    };
    let marked = said.rsplit_once(" (").and_then(|(text, mark)| {
        let (day, from) = mark.strip_suffix(')')?.split_once(", ")?;
        day.parse::<jiff::civil::Date>().ok()?;
        Some(Line {
            text: text.trim(),
            mark: Some(Mark { day, from, topic }),
        })
    });
    Some(marked.unwrap_or(Line {
        text: whole,
        mark: None,
    }))
}

pub(crate) fn lines(index: &str) -> impl Iterator<Item = Line<'_>> {
    index.lines().filter_map(read)
}

pub(crate) fn learned(index: &str) -> Vec<String> {
    lines(index)
        .filter(Line::learned)
        .map(|line| line.text.to_owned())
        .collect()
}

pub(crate) fn fits(index: &str) -> bool {
    index.len() <= INDEX_BYTES && index.lines().count() <= INDEX_LINES
}

fn joined(lines: &[&str]) -> String {
    let mut text = lines.join("\n");
    if !text.ends_with('\n') {
        text.push('\n');
    }
    text
}

pub(crate) fn add(index: &str, text: &str, mark: &Mark<'_>) -> Result<Option<String>, Refused> {
    if lines(index).any(|line| line.text == text) {
        return Ok(None);
    }
    let base = if index.trim().is_empty() {
        HEADER
    } else {
        index
    };
    let next = format!("{}\n{}\n", base.trim_end(), entry(text, mark));
    if fits(&next) || !fits(index) {
        Ok(Some(next))
    } else {
        Err(Refused::Full)
    }
}

pub(crate) fn replace(
    index: &str,
    old: &str,
    text: &str,
    mark: &Mark<'_>,
) -> Result<String, Refused> {
    let hits: Vec<usize> = index
        .lines()
        .enumerate()
        .filter(|(_, line)| read(line).is_some() && line.contains(old))
        .map(|(at, _)| at)
        .collect();
    match hits[..] {
        [] => Err(Refused::Missing),
        [hit] => {
            let new = entry(text, mark);
            let lines: Vec<&str> = index
                .lines()
                .enumerate()
                .map(|(at, line)| if at == hit { new.as_str() } else { line })
                .collect();
            Ok(joined(&lines))
        }
        [_, _, ..] => Err(Refused::Ambiguous),
    }
}

pub(crate) fn restate(
    index: &str,
    old: &str,
    new: Option<(&str, &str)>,
) -> Result<String, Refused> {
    let mut found = false;
    let mut kept: Vec<String> = Vec::new();
    for line in index.lines() {
        let Some(said) = read(line).filter(|said| said.text == old) else {
            kept.push(line.to_owned());
            continue;
        };
        found = true;
        if let Some((text, day)) = new {
            let mark = Mark {
                day,
                from: said.mark.map_or(YOU, |mark| match mark.from {
                    VOTES => VOTES,
                    _ => YOU,
                }),
                topic: said.mark.and_then(|mark| mark.topic),
            };
            if !lines(&kept.join("\n")).any(|line| line.text == text) {
                kept.push(entry(text, &mark));
            }
        }
    }
    if found {
        Ok(joined(&kept.iter().map(String::as_str).collect::<Vec<_>>()))
    } else {
        Err(Refused::Missing)
    }
}

pub(crate) fn forget(text: &str, words: &str) -> Option<String> {
    let words = words.to_lowercase();
    let mentions = |line: &str| line.to_lowercase().contains(&words);
    if !text.lines().any(mentions) {
        return None;
    }
    let kept: Vec<&str> = text.lines().filter(|line| !mentions(line)).collect();
    Some(joined(&kept))
}

pub(crate) fn undo(current: &str, before: &str, after: &str) -> Result<String, Refused> {
    if current == after {
        return Ok(before.to_owned());
    }
    let old: Vec<&str> = before.lines().collect();
    let added: Vec<&str> = after.lines().filter(|line| !old.contains(line)).collect();
    let only_added = after.lines().filter(|line| old.contains(line)).count() == old.len();
    if !only_added
        || added.is_empty()
        || !added.iter().any(|line| current.lines().any(|l| l == *line))
    {
        return Err(Refused::Changed);
    }
    let kept: Vec<&str> = current
        .lines()
        .filter(|line| !added.contains(line))
        .collect();
    Ok(joined(&kept))
}

#[cfg(test)]
mod tests {
    use super::*;

    const USER: Mark<'static> = Mark {
        day: "2026-12-25",
        from: "you",
        topic: None,
    };
    const CHAT: Mark<'static> = Mark {
        day: "2026-12-25",
        from: "Merge icon cache",
        topic: Some("icon cache.md"),
    };

    fn saved(index: &str, text: &str, mark: &Mark<'_>) -> String {
        add(index, text, mark).unwrap().unwrap()
    }

    #[test]
    fn a_note_is_added_once_with_its_date_and_source() {
        let index = saved("", "Ship on Fridays", &USER);
        assert_eq!(index, "# Memory\n- Ship on Fridays (2026-12-25, you)\n");
        assert_eq!(add(&index, "Ship on Fridays", &CHAT), Ok(None));
        let index = saved(&index, "0.1.1 reads the old cache", &CHAT);
        assert!(index.ends_with(
            "- 0.1.1 reads the old cache (2026-12-25, Merge icon cache) → [icon cache.md](<icon cache.md>)\n"
        ));
    }

    #[test]
    fn a_full_index_refuses_new_notes_until_something_goes() {
        let mut index = saved("", "first", &USER);
        for number in 0.. {
            match add(&index, &format!("note {number}"), &USER) {
                Ok(next) => index = next.unwrap(),
                Err(refused) => {
                    assert_eq!(refused, Refused::Full);
                    break;
                }
            }
        }
        assert!(fits(&index));
        let index = forget(&index, "note 7").unwrap();
        assert!(add(&index, "one more", &USER).unwrap().is_some());
    }

    #[test]
    fn replacing_needs_exactly_one_match() {
        let index = saved(
            &saved("", "Ship on Fridays", &USER),
            "Ship from main",
            &USER,
        );
        assert_eq!(
            replace(&index, "Fridays", "Ship on Mondays", &USER).unwrap(),
            "# Memory\n- Ship on Mondays (2026-12-25, you)\n- Ship from main (2026-12-25, you)\n"
        );
        assert_eq!(replace(&index, "Ship", "x", &USER), Err(Refused::Ambiguous));
        assert_eq!(
            replace(&index, "Tuesday", "x", &USER),
            Err(Refused::Missing)
        );
    }

    #[test]
    fn undo_restores_the_text_or_takes_back_only_its_own_line() {
        let before = saved("", "Ship on Fridays", &USER);
        let after = saved(&before, "Ship from main", &CHAT);
        assert_eq!(undo(&after, &before, &after).unwrap(), before);
        let later = saved(&after, "Use the median", &USER);
        assert_eq!(
            undo(&later, &before, &after).unwrap(),
            saved(&before, "Use the median", &USER)
        );
        let forgotten = forget(&after, "main").unwrap();
        assert_eq!(undo(&later, &after, &forgotten), Err(Refused::Changed));
        assert_eq!(undo("# Memory\n", &before, &after), Err(Refused::Changed));
    }

    #[test]
    fn only_dated_lines_from_chats_may_be_tidied() {
        for (line, text, movable) in [
            (
                "- Ship on Fridays (2026-12-25, you)",
                "Ship on Fridays",
                false,
            ),
            ("- 先说数字 (2026-12-30, votes)", "先说数字", false),
            ("- Ship on Fridays", "Ship on Fridays", false),
            (
                "- Uses a cache (see docs)",
                "Uses a cache (see docs)",
                false,
            ),
            ("- 启动用中位数 (2026-12-24, 定目标)", "启动用中位数", true),
            (
                "- Old cache (2026-12-25, Merge) → [a.md](<a.md>)",
                "Old cache",
                true,
            ),
        ] {
            let read = read(line).unwrap();
            assert_eq!((read.text, read.may_be_tidied()), (text, movable), "{line}");
        }
        assert_eq!(read("## Release"), None);
    }

    #[test]
    fn a_line_named_by_its_text_changes_or_goes_and_keeps_its_source() {
        let votes = Mark {
            from: VOTES,
            ..USER
        };
        let index = saved(&saved("", "Numbers first", &votes), "Ship from main", &CHAT);
        let reworded = restate(
            &index,
            "Numbers first",
            Some(("Lead with it", "2026-12-30")),
        );
        assert_eq!(
            learned(&reworded.unwrap()),
            ["Lead with it"],
            "a corrected preference stays one"
        );
        let mine = restate(&index, "Ship from main", Some(("Ship tags", "2026-12-30"))).unwrap();
        assert!(
            mine.ends_with("- Ship tags (2026-12-30, you) → [icon cache.md](<icon cache.md>)\n")
        );
        let gone = restate(&index, "Ship from main", None).unwrap();
        assert_eq!(lines(&gone).count(), 1);
        assert_eq!(restate(&index, "Ship", None), Err(Refused::Missing));
        let merged = restate(
            &index,
            "Ship from main",
            Some(("Numbers first", "2026-12-30")),
        );
        assert_eq!(lines(&merged.unwrap()).count(), 1);
    }
}
