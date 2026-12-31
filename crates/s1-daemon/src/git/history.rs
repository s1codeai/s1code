use std::collections::{BTreeSet, HashMap};
use std::hash::{DefaultHasher, Hash, Hasher};

use s1_protocol::git_history::{
    GitHistory, GitHistoryCommit, GitHistoryParams, GitHistoryPullRequest, GitHistoryRef,
    GitHistoryRefKind, GitHistorySync, GitHistoryThread,
};
use s1_protocol::model::ThreadSummary;
use s1_protocol::pull_request::{
    PullRequestStackLayer, ThreadPullRequestKey, visible_pull_requests,
};

use crate::forge::pull_requests::Repository;
use crate::pull_requests::derived_stack;

use super::*;

const PAGE_SIZE: usize = 40;
const MAX_HISTORY: usize = 10_000;
const MAX_LABELS: usize = 24;
const MAX_STACK_LAYERS: usize = 64;
const LOG_FORMAT: &str = "--format=%H%x00%h%x00%P%x00%an%x00%at%x00%s%x00%B";
const REF_FORMAT: &str = "--format=%(objectname)%00%(objecttype)%00%(*objectname)%00%(*objecttype)%00%(refname)%00%(symref)";

struct HistoryRef {
    id: String,
    full_name: String,
    badge: GitHistoryRef,
}

struct HistoryRefs<'a> {
    records: &'a [HistoryRef],
    by_name: HashMap<&'a str, &'a str>,
}

impl<'a> HistoryRefs<'a> {
    fn new(records: &'a [HistoryRef]) -> Self {
        let mut by_name = HashMap::with_capacity(records.len());
        for record in records {
            by_name
                .entry(record.full_name.as_str())
                .or_insert(record.id.as_str());
        }
        Self { records, by_name }
    }

    fn id(&self, name: &str) -> Option<&'a str> {
        self.by_name.get(name).copied()
    }

    fn branch_id(&self, remote: &str, branch: &str) -> Option<&'a str> {
        self.id(&format!("refs/remotes/{remote}/{branch}"))
            .or_else(|| self.id(&format!("refs/heads/{branch}")))
    }
}

struct HistoryStack<'a> {
    bases: BTreeSet<(&'a str, String)>,
    layers: Vec<(&'a str, PullRequestStackLayer)>,
}

impl Git {
    pub(crate) async fn history(
        &self,
        params: &GitHistoryParams,
        thread: &ThreadSummary,
        members: &[ThreadSummary],
    ) -> Result<GitHistory, RpcError> {
        if !self.is_repo().await? {
            return Ok(GitHistory::default());
        }
        let (status, default, refs, upstream, remotes, prefix) = tokio::join!(
            self.checkout_status(),
            self.default_branch(RemoteLookup::LocalRefs),
            self.history_refs(),
            self.line(&["rev-parse", "--symbolic-full-name", "@{upstream}"]),
            self.github_remotes(),
            self.prefix(),
        );
        let status = status?;
        let branch = parse_branch(&status);
        let mut refs = refs?;
        let mut result = GitHistory {
            repo: true,
            branch: branch.head,
            head: branch.head_sha,
            upstream: branch.upstream,
            ahead: branch.ahead,
            behind: branch.behind,
            dirty_files: u32::try_from(parse_status(&status, &prefix).files.len())
                .unwrap_or(u32::MAX),
            ..GitHistory::default()
        };
        for reference in &mut refs {
            reference.badge.current = reference.badge.kind == GitHistoryRefKind::Branch
                && result.branch.as_ref() == Some(&reference.badge.name);
        }

        let refs = HistoryRefs::new(&refs);
        let default = default.ok();
        let stack = history_stack(thread, &remotes);
        let upstream = upstream.as_deref().and_then(|name| refs.id(name));
        let mut tips = Vec::new();
        tips.extend(result.head.iter().map(String::as_str));
        tips.extend(upstream);
        if let Some(default) = &default {
            tips.extend(refs.id(&default.reference()));
            tips.extend(refs.id(&format!("refs/heads/{}", default.name)));
        }
        for (remote, branch) in &stack.bases {
            tips.extend(refs.branch_id(remote, branch));
        }
        for (remote, layer) in &stack.layers {
            tips.extend(refs.branch_id(remote, &layer.head_branch));
        }
        let mut seen = BTreeSet::new();
        tips.retain(|id| seen.insert(*id));

        let revision = revision(&tips, result.head.as_deref(), upstream);
        let offset = page_offset(params.cursor.as_deref(), &revision)?;
        result.reset = params.cursor.is_some() && offset == 0;
        if tips.is_empty() {
            return Ok(result);
        }
        let (commits, sync) = tokio::try_join!(
            self.history_page(&tips, offset),
            self.history_sync(
                result.head.as_deref(),
                upstream,
                branch.ahead.max(branch.behind)
            ),
        )?;
        let mut commits = commits;
        if commits.len() > PAGE_SIZE {
            commits.pop();
            let next = offset + commits.len();
            if next < MAX_HISTORY {
                result.next = Some(format!("{next}:{revision}"));
            } else {
                result.limited = true;
            }
        }
        add_badges(
            &mut commits,
            &refs,
            &sync,
            thread,
            members,
            &stack,
            &remotes,
        );
        result.commits = commits;
        Ok(result)
    }

    async fn history_refs(&self) -> Result<Vec<HistoryRef>, RpcError> {
        let args = [
            "for-each-ref",
            REF_FORMAT,
            "refs/heads",
            "refs/remotes",
            "refs/tags",
        ];
        let output = self.history_output(&args).await?;
        let mut refs = Vec::new();
        for line in output
            .split(|&byte| byte == b'\n')
            .filter(|line| !line.is_empty())
        {
            let fields: Vec<_> = line.split(|&byte| byte == 0).map(lossy).collect();
            let [id, kind, peeled, peeled_kind, full_name, symbolic] = fields.as_slice() else {
                return Err(git_failed(&args));
            };
            if !symbolic.is_empty() {
                continue;
            }
            let id = match (kind.as_str(), peeled_kind.as_str()) {
                ("commit", _) => id.clone(),
                ("tag", "commit") => peeled.clone(),
                ("tag", "tag") => match self.resolve(full_name).await {
                    Ok(id) => id,
                    Err(_) => continue,
                },
                _ => continue,
            };
            if let Some(badge) = ref_badge(full_name) {
                refs.push(HistoryRef {
                    id,
                    full_name: full_name.clone(),
                    badge,
                });
            }
        }
        Ok(refs)
    }

    async fn history_output(&self, args: &[&str]) -> Result<Vec<u8>, RpcError> {
        let command = self
            .command(args)
            .max_output_bytes(LISTING_MAX_OUTPUT_BYTES)
            .timeout(LISTING_TIMEOUT);
        let output = self.run(args, command).await?;
        if output.stdout_truncated {
            return Err(git_failed(args).with("reason", "output_limit"));
        }
        Ok(output.stdout)
    }

    async fn history_page(
        &self,
        tips: &[&str],
        offset: usize,
    ) -> Result<Vec<GitHistoryCommit>, RpcError> {
        let limit = format!("--max-count={}", PAGE_SIZE + 1);
        let skip = format!("--skip={offset}");
        let mut args = vec![
            "log",
            "-z",
            "--topo-order",
            "--no-color",
            "--no-show-signature",
            "--encoding=UTF-8",
            LOG_FORMAT,
            &limit,
            &skip,
        ];
        args.extend_from_slice(tips);
        args.push("--");
        let output = self.history_output(&args).await?;
        parse_history(&output).ok_or_else(|| git_failed(&args))
    }

    async fn history_sync(
        &self,
        head: Option<&str>,
        upstream: Option<&str>,
        divergence: u32,
    ) -> Result<HashMap<String, GitHistorySync>, RpcError> {
        let (Some(head), Some(upstream)) = (head, upstream) else {
            return Ok(HashMap::new());
        };
        if divergence == 0 || head == upstream {
            return Ok(HashMap::new());
        }
        let range = format!("{head}...{upstream}");
        let limit = format!("--max-count={MAX_HISTORY}");
        let args = [
            "rev-list",
            "--left-right",
            "--topo-order",
            &limit,
            &range,
            "--",
        ];
        let output = self.history_output(&args).await?;
        lossy(&output)
            .lines()
            .map(|line| {
                if let Some(id) = line.strip_prefix('<') {
                    Ok((id.to_owned(), GitHistorySync::Outgoing))
                } else if let Some(id) = line.strip_prefix('>') {
                    Ok((id.to_owned(), GitHistorySync::Incoming))
                } else {
                    Err(git_failed(&args))
                }
            })
            .collect()
    }
}

fn revision(tips: &[&str], head: Option<&str>, upstream: Option<&str>) -> String {
    let mut hasher = DefaultHasher::new();
    (tips, head, upstream).hash(&mut hasher);
    format!("{:016x}", hasher.finish())
}

fn page_offset(cursor: Option<&str>, revision: &str) -> Result<usize, RpcError> {
    let Some(cursor) = cursor else { return Ok(0) };
    let invalid = || RpcError::new(ErrorCode::InvalidParams).with("field", "cursor");
    let (offset, page_revision) = cursor.split_once(':').ok_or_else(invalid)?;
    let offset: usize = offset.parse().map_err(|_| invalid())?;
    if !(1..MAX_HISTORY).contains(&offset) || page_revision.len() != revision.len() {
        return Err(invalid());
    }
    Ok(if page_revision == revision { offset } else { 0 })
}

fn ref_badge(full_name: &str) -> Option<GitHistoryRef> {
    let (prefix, name) = full_name.strip_prefix("refs/")?.split_once('/')?;
    let kind = match prefix {
        "heads" => GitHistoryRefKind::Branch,
        "remotes" => GitHistoryRefKind::Remote,
        "tags" => GitHistoryRefKind::Tag,
        _ => return None,
    };
    Some(GitHistoryRef {
        name: name.to_owned(),
        kind,
        current: false,
    })
}

fn pr_remote<'a>(
    remotes: &'a [(String, Repository)],
    key: &ThreadPullRequestKey,
) -> Option<&'a str> {
    remotes
        .iter()
        .filter(|(_, repo)| {
            repo.host.as_str().eq_ignore_ascii_case(&key.host)
                && repo.name_with_owner().eq_ignore_ascii_case(&key.repository)
        })
        .min_by_key(|(name, _)| name.as_str() != "origin")
        .map(|(name, _)| name.as_str())
}

fn parse_history(output: &[u8]) -> Option<Vec<GitHistoryCommit>> {
    if output.is_empty() {
        return Some(Vec::new());
    }
    output
        .strip_suffix(&[0])
        .unwrap_or(output)
        .split(|&byte| byte == 0)
        .collect::<Vec<_>>()
        .chunks(7)
        .map(|fields| {
            let [sha, short, parents, author, time, subject, message] = fields else {
                return None;
            };
            let time_ms = std::str::from_utf8(time)
                .ok()?
                .parse::<i64>()
                .ok()?
                .checked_mul(1_000)?;
            Some(GitHistoryCommit {
                commit: GitCommit {
                    sha: lossy(sha),
                    short: lossy(short),
                    subject: bounded(subject, 2_048),
                    author: bounded(author, 1_024),
                    time_ms,
                },
                message: bounded(message, 32_768),
                parents: lossy(parents)
                    .split_ascii_whitespace()
                    .map(str::to_owned)
                    .collect(),
                refs: Vec::new(),
                threads: Vec::new(),
                pull_requests: Vec::new(),
                sync: None,
            })
        })
        .collect()
}

fn bounded(bytes: &[u8], max: usize) -> String {
    let mut value = lossy(bytes);
    if value.len() > max {
        value.truncate(value.floor_char_boundary(max));
        value.push('…');
    }
    value
}

fn history_stack<'a>(
    thread: &ThreadSummary,
    remotes: &'a [(String, Repository)],
) -> HistoryStack<'a> {
    let links = visible_pull_requests(thread);
    let mut result = HistoryStack {
        bases: BTreeSet::new(),
        layers: Vec::new(),
    };
    for link in &links {
        let Some(remote) = pr_remote(remotes, &link.identity.key) else {
            continue;
        };
        if let Some(stack) = &link.stack {
            result.bases.insert((remote, stack.stack.base.clone()));
            result.layers.extend(
                stack
                    .stack
                    .layers
                    .iter()
                    .take(MAX_STACK_LAYERS)
                    .cloned()
                    .map(|layer| (remote, layer)),
            );
        } else if let Some(stack) = derived_stack(&links, &link.identity.key) {
            result.bases.insert((remote, stack.base));
            result.layers.extend(
                stack
                    .layers
                    .into_iter()
                    .take(MAX_STACK_LAYERS)
                    .map(|entry| (remote, entry.layer)),
            );
        }
        if result.layers.len() >= MAX_STACK_LAYERS {
            result.layers.truncate(MAX_STACK_LAYERS);
            break;
        }
    }
    result
}

fn add_badges(
    commits: &mut [GitHistoryCommit],
    refs: &HistoryRefs<'_>,
    sync: &HashMap<String, GitHistorySync>,
    thread: &ThreadSummary,
    members: &[ThreadSummary],
    stack: &HistoryStack<'_>,
    remotes: &[(String, Repository)],
) {
    let mut labels: HashMap<_, Vec<_>> = HashMap::new();
    for reference in refs.records {
        labels
            .entry(reference.id.as_str())
            .or_default()
            .push(&reference.badge);
    }
    let mut threads: HashMap<_, Vec<_>> = HashMap::new();
    let mut prs: HashMap<_, Vec<_>> = HashMap::new();
    for member in members
        .iter()
        .filter(|member| member.project_id == thread.project_id)
    {
        if member.thread_id != thread.thread_id
            && !member.archived
            && !member.worktree_removed
            && member.worktree_setup.is_none()
            && let Some(branch) = member
                .git_status
                .as_ref()
                .map_or(member.branch.as_ref(), |status| status.branch.as_ref())
            && let Some(id) = refs.id(&format!("refs/heads/{branch}"))
        {
            let badges = threads.entry(id).or_default();
            if badges.len() < MAX_LABELS {
                badges.push(GitHistoryThread {
                    thread_id: Some(member.thread_id.clone()),
                    title: member.title.clone(),
                    worktree: member.worktree_path.is_some(),
                });
            }
        }
        for link in visible_pull_requests(member) {
            if let Some(snapshot) = link.snapshot
                && let Some(remote) = pr_remote(remotes, &link.identity.key)
                && let Some(id) = refs.branch_id(remote, &snapshot.head_branch)
            {
                prs.entry(id).or_default().push(GitHistoryPullRequest {
                    number: link.identity.key.number.get(),
                    state: snapshot.state,
                    draft: snapshot.is_draft,
                });
            }
        }
    }
    for (remote, layer) in &stack.layers {
        if let Some(id) = layer
            .head_sha
            .as_deref()
            .or_else(|| refs.branch_id(remote, &layer.head_branch))
        {
            prs.entry(id).or_default().push(GitHistoryPullRequest {
                number: layer.number.get(),
                state: layer.state,
                draft: layer.is_draft.unwrap_or(false),
            });
        }
    }
    for commit in commits {
        let id = commit.commit.sha.as_str();
        let mut badges = labels.remove(id).unwrap_or_default();
        badges.sort_by_key(|badge| !badge.current);
        commit.refs = badges.into_iter().take(MAX_LABELS).cloned().collect();
        commit.threads = threads.remove(id).unwrap_or_default();
        commit.pull_requests = prs.remove(id).unwrap_or_default();
        commit.pull_requests.sort_by_key(|pr| pr.number);
        commit.pull_requests.dedup_by_key(|pr| pr.number);
        commit.pull_requests.truncate(MAX_LABELS);
        commit.sync = sync.get(id).copied();
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn branch_lookup_prefers_the_remote_and_keeps_the_first_decoded_name() {
        let record = |name: &str, id: &str| HistoryRef {
            full_name: name.into(),
            id: id.into(),
            badge: ref_badge(name).unwrap(),
        };
        let records = [
            record("refs/heads/feat", "local"),
            record("refs/remotes/origin/feat", "remote"),
            record("refs/heads/feat", "later"),
        ];
        let refs = HistoryRefs::new(&records);
        assert_eq!(refs.branch_id("origin", "feat"), Some("remote"));
        assert_eq!(refs.branch_id("upstream", "feat"), Some("local"));
        assert_eq!(refs.branch_id("origin", "unknown"), None);
    }
}
