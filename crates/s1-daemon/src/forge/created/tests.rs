use super::created_pull_requests;

fn linked(command: &str, output: &str) -> Vec<String> {
    created_pull_requests(command, output)
        .into_iter()
        .map(|identity| {
            format!(
                "{}/{}#{}",
                identity.key.host, identity.key.repository, identity.key.number
            )
        })
        .collect()
}

fn numbers(command: &str, output: &str) -> Vec<u32> {
    created_pull_requests(command, output)
        .into_iter()
        .map(|identity| identity.key.number.get())
        .collect()
}

#[test]
fn links_what_a_create_command_printed() {
    let cases: [(&str, &str, &str, &[u32]); 14] = [
        (
            "a plain create",
            r#"gh pr create --base main --head feature --title "fix: 7 things" --body-file /tmp/body.md"#,
            "https://github.com/owner/repository/pull/124\n",
            &[124],
        ),
        (
            "a Codex shell wrapper after a push",
            r#"/bin/zsh -lc "git push -u origin feature 2>&1 | tail -2 && gh pr create --fill""#,
            "remote: Create a pull request for 'feature' on GitHub by visiting:\nremote:      https://github.com/owner/repository/pull/new/feature\nhttps://github.com/owner/repository/pull/124",
            &[124],
        ),
        (
            "an older pull request read in the same command",
            "gh pr view 120 --json url --jq .url && gh pr create --fill",
            "https://github.com/owner/repository/pull/120\nhttps://github.com/owner/repository/pull/124",
            &[124],
        ),
        (
            "gh's new alias",
            "gh pr new --fill",
            "https://github.com/owner/repository/pull/7",
            &[7],
        ),
        (
            "a create whose quoted heredoc body has a lone quote and mentions a listing command",
            "gh pr create --title \"x\" --body \"$(cat <<'EOF'\nA 5\" margin; see gh pr status\nuses gh api\nEOF\n)\"",
            "https://github.com/owner/repository/pull/42",
            &[42],
        ),
        (
            "a create whose multiline quoted heredoc body has a lone quote and mentions a listing command",
            "gh pr create --title \"x\" --body \"$(\ncat <<'EOF'\nA 5\" margin; see gh pr status\nuses gh api\nEOF\n)\"",
            "https://github.com/owner/repository/pull/42",
            &[42],
        ),
        (
            "a create piped from a heredoc that mentions an older pull request",
            "cat <<'EOF' | gh pr create --body-file -\nSupersedes https://github.com/owner/repository/pull/120\nbody with gh pr list\nEOF",
            "https://github.com/owner/repository/pull/120\nhttps://github.com/owner/repository/pull/124",
            &[124],
        ),
        (
            "a create chained after multiple heredocs on the opener line",
            "diff <<'A' <<-'B' && gh pr create --fill\nB\ngh pr list\nA\n\tgh pr list\n\tB",
            "https://github.com/owner/repository/pull/125",
            &[125],
        ),
        (
            "a create after a here-string writes its body file",
            "base64 --decode <<<VXBkYXRlCg== > /tmp/body.md\ngh pr create --repo owner/another-repository --head feature --title \"Update\" --body-file /tmp/body.md",
            "https://github.com/owner/another-repository/pull/124",
            &[124],
        ),
        (
            "a create after quoted heredoc text",
            "echo '<<EOF'; gh pr create --fill\ntrue",
            "<<EOF\nhttps://github.com/owner/repository/pull/31",
            &[31],
        ),
        (
            "a create after a comment mentioning a heredoc",
            "# <<EOF\ngh pr create --fill\ntrue",
            "https://github.com/owner/repository/pull/32",
            &[32],
        ),
        (
            "a create through rtk and a timeout",
            "timeout 60 rtk gh pr create --fill",
            "https://github.com/owner/repository/pull/9\r\n",
            &[9],
        ),
        (
            "a create continued over several lines",
            "gh pr create \\\n  --title \"fix: trim\" \\\n  --body \"$(cat <<'EOF'\n## Summary\n- it's done, see gh pr list\nEOF\n)\"",
            "Warning: 1 uncommitted change\nhttps://github.com/owner/repository/pull/11",
            &[11],
        ),
        (
            "a create in a command substitution",
            "url=$(gh pr create --fill) && echo \"$url\"",
            "https://github.com/owner/repository/pull/10",
            &[10],
        ),
    ];
    for (name, command, output, expected) in cases {
        assert_eq!(numbers(command, output), expected, "{name}");
    }
}

#[test]
fn links_nothing_it_cannot_prove_the_command_created() {
    let cases: [(&str, &str, &str); 14] = [
        (
            "an escaped < before a heredoc keeps its create as data",
            "printf \"%s\\n\" \"$PR_URL\" \\<<<EOF\ngh pr create --fill\nEOF",
            "https://github.com/owner/repository/pull/124\n<",
        ),
        (
            "a read with no create",
            "gh pr view 124 --json url --jq .url",
            "https://github.com/owner/repository/pull/124",
        ),
        (
            "a create command quoted in another program's query",
            "sqlite3 audit.db \"select output from items where input like '%gh pr create%'\"",
            "https://github.com/owner/repository/pull/124",
        ),
        (
            "more URLs than create commands",
            "gh pr view --json url --jq .url && gh pr create --fill",
            "https://github.com/owner/repository/pull/120\nhttps://github.com/owner/repository/pull/124",
        ),
        (
            "a create beside a command that lists other pull requests",
            "gh pr list --json url --jq '.[].url' && gh pr create --fill > /dev/null",
            "https://github.com/owner/repository/pull/120",
        ),
        (
            "a create command in heredoc text beside escaped quotes",
            "echo \\' <<EOF \\'\ngh pr create --fill\nEOF\ngh pr view --json url --jq .url",
            "' '\nhttps://github.com/owner/repository/pull/31",
        ),
        (
            "a create command in heredoc text after an ANSI-C quote",
            "printf '%s\\n' $'it\\'s'; cat <<EOF\n'\ngh pr create --fill\nEOF\ngh pr view --json url --jq .url",
            "it's\nhttps://github.com/owner/repository/pull/124",
        ),
        (
            "a create command in heredoc text after an escaped space before #",
            "echo \\ # <<EOF\ngh pr create --fill\nEOF\ngh pr view --json url --jq .url",
            " #\nhttps://github.com/owner/repository/pull/124",
        ),
        (
            "a create beside a named read after a comment with an apostrophe",
            "# don't treat <<EOF as code\ngh pr create --fill >/dev/null\ngh pr view 31 --json url --jq .url",
            "https://github.com/owner/repository/pull/31",
        ),
        (
            "a create beside a named read after heredoc text with an apostrophe",
            "echo '<<FAKE'; cat <<EOF\n'\nEOF\ngh pr create --fill >/dev/null\ngh pr view 31 --json url --jq .url",
            "<<FAKE\n'\nhttps://github.com/owner/repository/pull/31",
        ),
        (
            "a GitLab merge request, which s1code does not link",
            "glab mr create --fill --yes",
            "!3 Fix the thing (feature)\n https://gitlab.com/owner/repository/-/merge_requests/3\n",
        ),
        (
            "a URL inside a sentence",
            "gh pr create --fill",
            "Created https://github.com/owner/repository/pull/124",
        ),
        (
            "a create subcommand that does not end its word",
            "gh pr create#x --fill",
            "https://github.com/owner/repository/pull/124",
        ),
        (
            "a create echoed as text",
            "echo \"gh pr create\"",
            "https://github.com/owner/repository/pull/124",
        ),
    ];
    for (name, command, output) in cases {
        assert_eq!(linked(command, output), Vec::<String>::new(), "{name}");
    }
}

#[test]
fn a_long_unclosed_body_quote_is_read_once() {
    let command = format!("gh pr create --body \"{}", "$(<<A\nA\n".repeat(200));
    assert_eq!(
        numbers(&command, "https://github.com/owner/repository/pull/42"),
        [42]
    );
}

#[test]
fn keys_each_created_pull_request_once_by_its_host_repository_and_number() {
    assert_eq!(
        linked(
            "gh pr create --fill && gh pr create --repo owner/other --fill",
            "https://github.com/Owner/Repository/pull/5\nhttps://github.com/owner/other/pull/5\nhttps://github.com/owner/other/pull/5/",
        ),
        ["github.com/Owner/Repository#5", "github.com/owner/other#5"]
    );
}
