use std::path::{Path, PathBuf};

use percent_encoding::percent_decode_str;
use s1_protocol::asset::{LinkTarget, PreviewKind, embedded, link_targets, workspace_preview};

const MOST: usize = 4;

fn shows(path: &str) -> bool {
    matches!(
        workspace_preview(path).0,
        PreviewKind::Image | PreviewKind::Video
    )
}

fn ends(line: &str) -> impl Iterator<Item = usize> {
    line.match_indices('.').filter_map(|(dot, _)| {
        let rest = &line[dot + 1..];
        let length = rest
            .find(|c: char| !c.is_ascii_alphanumeric())
            .unwrap_or(rest.len());
        let end = dot + 1 + length;
        shows(&line[dot..end]).then_some(end)
    })
}

fn starts(line: &str) -> impl Iterator<Item = usize> {
    let mut before = None;
    line.char_indices().filter_map(move |(at, c)| {
        let opens = before.is_none_or(|before: char| {
            !before.is_ascii_alphanumeric() && (c == '/' || !before.is_alphanumeric())
        });
        before = Some(c);
        (opens && !c.is_whitespace()).then_some(at)
    })
}

fn found(line: &str, roots: &[PathBuf]) -> Vec<PathBuf> {
    let mut files = Vec::new();
    let mut from = 0;
    for end in ends(line) {
        let file = starts(line)
            .filter(|start| (from..end).contains(start))
            .find_map(|start| {
                let name = Path::new(&line[start..end]);
                let mut places = roots.iter().map(|root| root.join(name));
                places.find(|place| place.is_file())
            });
        if let Some(file) = file {
            files.push(file);
            from = end;
        }
    }
    files
}

pub(super) fn named_in<'a>(
    texts: impl IntoIterator<Item = &'a str>,
    roots: &[PathBuf],
) -> Vec<String> {
    let mut files: Vec<String> = Vec::new();
    for file in texts
        .into_iter()
        .flat_map(str::lines)
        .flat_map(|line| found(line, roots))
    {
        let file = file.to_string_lossy().into_owned();
        if files.len() < MOST && !files.contains(&file) {
            files.push(file);
        }
    }
    files
}

fn shown(link: &LinkTarget, file: &str) -> bool {
    let target = link.target.as_str();
    let path = target.strip_prefix("file://").unwrap_or(target);
    (path == file || percent_decode_str(path).decode_utf8_lossy() == file)
        && (link.image || workspace_preview(file).0 != PreviewKind::Image)
}

pub(super) fn missing_in(text: &str, files: &[String]) -> Vec<String> {
    let targets = link_targets(text);
    files
        .iter()
        .filter(|file| !targets.iter().any(|target| shown(target, file)))
        .map(|file| embedded(file))
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_picture_is_found_however_it_is_written() {
        let dir = tempfile::tempdir().unwrap();
        let root = dir.path().to_path_buf();
        for name in [
            "a.png",
            "two words.jpg",
            "图标-浅色.png",
            "run.mp4",
            "notes.md",
        ] {
            std::fs::write(root.join(name), "x").unwrap();
        }
        let whole = |name: &str| root.join(name).to_string_lossy().into_owned();
        let roots = [root.clone()];
        let read = |text: &str| named_in([text], &roots);
        for (text, expected) in [
            (format!("见{}，看左边", whole("a.png")), vec!["a.png"]),
            (
                format!("![x]({})", whole("two words.jpg")),
                vec!["two words.jpg"],
            ),
            (
                "`图标-浅色.png` and run.mp4.".into(),
                vec!["图标-浅色.png", "run.mp4"],
            ),
            ("a.png, then a.png again".into(), vec!["a.png"]),
            ("notes.md, gone.png, v1.2".into(), vec![]),
        ] {
            let expected: Vec<String> = expected.into_iter().map(whole).collect();
            assert_eq!(read(&text), expected, "{text}");
        }
    }

    #[test]
    fn only_what_the_message_does_not_show_is_added() {
        let files = ["/a/b c.png".to_owned(), "/a/run.mp4".to_owned()];
        assert_eq!(
            missing_in("Done, look at /a/b c.png", &files),
            ["![b c.png](/a/b%20c.png)", "[run.mp4](/a/run.mp4)"]
        );
        for shown in [
            "![x](</a/b c.png>) [film](/a/run.mp4)",
            "[![x](/a/b%20c.png \"b\")](/a/b%20c.png) and <x> [film](file:///a/run.mp4)",
        ] {
            assert!(missing_in(shown, &files).is_empty(), "{shown}");
        }
        for hidden in [
            "[x](/a/b%20c.png) [film](/a/run.mp4)",
            "`![x](/a/b%20c.png)` [film](/a/run.mp4)",
            "![x](/a/b%20c.png.zip) [film](/a/run.mp4)",
        ] {
            assert_eq!(missing_in(hidden, &files), ["![b c.png](/a/b%20c.png)"]);
        }
    }
}
