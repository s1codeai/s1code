use super::*;

const RECORD: u8 = 0x1e;
const FIELD: char = '\x1f';
const SEARCH_MAX_OUTPUT_BYTES: usize = 1_000_000;

pub(crate) struct CommitText {
    pub short: String,
    pub day: String,
    pub text: String,
}

pub(crate) struct FoundLine {
    pub path: String,
    pub line: String,
    pub text: String,
}

impl Git {
    pub(crate) async fn recent_commits(&self, most: usize, since: Option<&str>) -> Vec<CommitText> {
        let count = format!("--max-count={most}");
        let since = since.map(|day| format!("--since={day}"));
        let mut args = vec!["log", "--no-merges", &count, "--format=%h%x1f%cs%x1f%B%x1e"];
        args.extend(since.as_deref());
        let Ok(out) = self.listing(&args, RECORD).await else {
            return Vec::new();
        };
        lossy(&out)
            .split(char::from(RECORD))
            .filter_map(|record| {
                let mut fields = record.trim_start().splitn(3, FIELD);
                Some(CommitText {
                    short: fields.next()?.to_owned(),
                    day: fields.next()?.to_owned(),
                    text: fields.next()?.to_owned(),
                })
            })
            .collect()
    }

    pub(crate) async fn lines_matching(&self, pattern: &str, paths: &[&str]) -> Vec<FoundLine> {
        let mut args = vec!["grep", "-nIzE", "--untracked", "-e", pattern, "--"];
        args.extend(paths);
        let command = self
            .command(&args)
            .allow_non_zero_exit()
            .max_output_bytes(SEARCH_MAX_OUTPUT_BYTES)
            .timeout(LISTING_TIMEOUT);
        let Ok(output) = self.run(&args, command).await else {
            return Vec::new();
        };
        lossy(&whole_records(output, b'\n'))
            .lines()
            .filter_map(|found| {
                let mut fields = found.splitn(3, '\0');
                Some(FoundLine {
                    path: fields.next()?.to_owned(),
                    line: fields.next()?.to_owned(),
                    text: fields.next()?.trim().to_owned(),
                })
            })
            .collect()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[tokio::test]
    async fn commits_and_lines_come_with_their_place() {
        let root = tempfile::tempdir().unwrap();
        let git = Git::new(root.path(), None);
        let run = async |args: &[&str]| {
            assert!(git.run(args, git.command(args)).await.unwrap().success())
        };
        run(&["init", "-q", "-b", "main"]).await;
        run(&["config", "user.name", "Test"]).await;
        run(&["config", "user.email", "test@example.com"]).await;
        assert!(git.recent_commits(5, None).await.is_empty());
        std::fs::write(root.path().join("a b.rs"), "one\n  two a/b#7: fix\n").unwrap();
        run(&["add", "."]).await;
        run(&["commit", "-q", "-m", "First\n\nWaits for a/b#7"]).await;
        std::fs::write(root.path().join("new.txt"), "a/b#8\n").unwrap();

        let commits = git.recent_commits(5, None).await;
        assert_eq!(commits.len(), 1);
        assert_eq!(commits[0].text.trim(), "First\n\nWaits for a/b#7");
        assert_eq!(commits[0].day.len(), 10);
        let found: Vec<_> = git
            .lines_matching("a/b#[0-9]+", &[".", ":!*.txt"])
            .await
            .into_iter()
            .map(|found| (found.path, found.line, found.text))
            .collect();
        assert_eq!(
            found,
            [("a b.rs".into(), "2".into(), "two a/b#7: fix".into())]
        );
        assert_eq!(git.lines_matching("a/b#[0-9]+", &["."]).await.len(), 2);
    }
}
