use std::collections::{BTreeMap, BTreeSet, HashMap};
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::Duration;

use s1_protocol::ids::{ProjectId, ThreadId};
use s1_protocol::model::{
    PendingPermission, PendingRequestKind, ProjectSummary, ThreadStatus, ThreadSummary, Timestamp,
};
use s1_protocol::steward::{
    MAX_IDLE_THRESHOLD_MINUTES, MIN_IDLE_THRESHOLD_MINUTES, OverlappingThreadRef,
    ProposalActionKind, ProposalPayload, StalledReason, StewardRecord, StewardWatchCategory,
};
use tokio::sync::Semaphore;
use tokio::task::JoinSet;

use super::patrol::DiscoveryBatch;
use crate::engine::Engine;
use crate::git::{Git, WorkingTreeSnapshot};
use crate::runtime::checkout_of;
use crate::store::LatestTurnInfo;
use crate::store::steward::DiscoveredProposal;
use crate::worktree::directory::real_location;

const MAX_CHECKOUTS_PER_PATROL: usize = 30;
const CHECKOUT_SCAN_CONCURRENCY: usize = 4;
const GIT_SCAN_TIMEOUT: Duration = Duration::from_secs(5);
const STALLED_MAX_MINUTES: u32 = 15;
const UNCOMMITTED_SAMPLE_PATHS: usize = 5;
const FILE_OVERLAP_SAMPLE_PATHS: usize = 8;

struct CheckoutGroup {
    real_path: PathBuf,
    any_busy: bool,
    owner: Option<ThreadSummary>,
    owner_has_turn: bool,
    owner_activity_at: Timestamp,
    sort_key: Timestamp,
}

struct ScannedCheckout {
    group: CheckoutGroup,
    snapshot: WorkingTreeSnapshot,
    branch_paths: Vec<String>,
}

fn idle_threshold_ms(record: &StewardRecord) -> i64 {
    let minutes = record
        .idle_threshold_minutes
        .clamp(MIN_IDLE_THRESHOLD_MINUTES, MAX_IDLE_THRESHOLD_MINUTES);
    i64::from(minutes) * 60_000
}

fn stalled_threshold_ms(record: &StewardRecord) -> i64 {
    let minutes = record
        .idle_threshold_minutes
        .clamp(MIN_IDLE_THRESHOLD_MINUTES, MAX_IDLE_THRESHOLD_MINUTES)
        .min(STALLED_MAX_MINUTES);
    i64::from(minutes) * 60_000
}

fn minutes_elapsed(now: Timestamp, since: Timestamp) -> u32 {
    u32::try_from((now.saturating_sub(since) / 60_000).max(0)).unwrap_or(u32::MAX)
}

fn is_thread_busy(
    engine: &Engine,
    thread: &ThreadSummary,
    latest_turns: &HashMap<ThreadId, LatestTurnInfo>,
) -> bool {
    thread.status.is_busy()
        || latest_turns
            .get(&thread.thread_id)
            .is_some_and(|turn| turn.ended_at.is_none())
        || engine.store().queue_len(&thread.thread_id).unwrap_or(0) > 0
}

fn thread_activity(
    thread: &ThreadSummary,
    latest_turns: &HashMap<ThreadId, LatestTurnInfo>,
) -> (bool, Timestamp) {
    match latest_turns
        .get(&thread.thread_id)
        .and_then(|turn| turn.ended_at)
    {
        Some(ended_at) => (true, ended_at),
        None => (false, thread.updated_at),
    }
}

fn active_project_threads(
    engine: &Engine,
    project_id: &ProjectId,
    record: &StewardRecord,
) -> Vec<ThreadSummary> {
    engine
        .store()
        .threads()
        .unwrap_or_default()
        .into_iter()
        .filter(|thread| {
            &thread.project_id == project_id
                && !thread.archived
                && record.thread_id.as_ref() != Some(&thread.thread_id)
        })
        .collect()
}

fn build_checkout_groups(
    engine: &Engine,
    project: &ProjectSummary,
    threads: &[ThreadSummary],
    latest_turns: &HashMap<ThreadId, LatestTurnInfo>,
) -> Vec<CheckoutGroup> {
    let mut grouped: BTreeMap<PathBuf, Vec<&ThreadSummary>> = BTreeMap::new();
    for thread in threads {
        if thread.worktree_removed || thread.worktree_setup.is_some() {
            continue;
        }
        let checkout = checkout_of(thread, &project.workspace_root);
        let Some(real_path) = real_location(&checkout) else {
            continue;
        };
        grouped.entry(real_path).or_default().push(thread);
    }
    let mut groups: Vec<CheckoutGroup> = grouped
        .into_iter()
        .map(|(real_path, members)| {
            let mut any_busy = false;
            let mut best: Option<((bool, Timestamp, String), &ThreadSummary, Timestamp)> = None;
            let mut sort_key = 0i64;
            for member in members {
                any_busy |= is_thread_busy(engine, member, latest_turns);
                let (has_turn, activity_at) = thread_activity(member, latest_turns);
                sort_key = sort_key.max(activity_at);
                let key = (has_turn, activity_at, member.thread_id.as_str().to_owned());
                if best.as_ref().is_none_or(|(best_key, _, _)| key > *best_key) {
                    best = Some((key, member, activity_at));
                }
            }
            let (owner, owner_has_turn, owner_activity_at) = match best {
                Some(((has_turn, _, _), member, activity_at)) => {
                    (Some(member.clone()), has_turn, activity_at)
                }
                None => (None, false, 0),
            };
            CheckoutGroup {
                real_path,
                any_busy,
                owner,
                owner_has_turn,
                owner_activity_at,
                sort_key,
            }
        })
        .collect();
    groups.sort_by_key(|a| std::cmp::Reverse(a.sort_key));
    groups.truncate(MAX_CHECKOUTS_PER_PATROL);
    groups
}

async fn scan_checkout(
    path: &Path,
    path_env: Option<&str>,
    need_branch_paths: bool,
) -> Option<(WorkingTreeSnapshot, Vec<String>)> {
    let git = Git::new(path, path_env);
    let snapshot = git.working_tree_snapshot().await.ok()??;
    let branch_paths = if need_branch_paths && !snapshot.is_default_ref {
        match snapshot.default_ref.as_deref() {
            Some(base_ref) => git.branch_changed_paths(base_ref).await.unwrap_or_default(),
            None => Vec::new(),
        }
    } else {
        Vec::new()
    };
    Some((snapshot, branch_paths))
}

async fn scan_checkout_groups(
    engine: &Engine,
    groups: Vec<CheckoutGroup>,
    need_branch_paths: bool,
) -> Vec<ScannedCheckout> {
    if groups.is_empty() {
        return Vec::new();
    }
    let path_env = engine.launcher().env().get("PATH").cloned();
    let permits = Arc::new(Semaphore::new(CHECKOUT_SCAN_CONCURRENCY));
    let mut set = JoinSet::new();
    for (index, group) in groups.into_iter().enumerate() {
        let permits = permits.clone();
        let path_env = path_env.clone();
        set.spawn(async move {
            let Ok(_permit) = permits.acquire_owned().await else {
                return None;
            };
            let path = group.real_path.clone();
            match tokio::time::timeout(
                GIT_SCAN_TIMEOUT,
                scan_checkout(&path, path_env.as_deref(), need_branch_paths),
            )
            .await
            {
                Ok(Some((snapshot, branch_paths))) => Some((
                    index,
                    ScannedCheckout {
                        group,
                        snapshot,
                        branch_paths,
                    },
                )),
                Ok(None) => None,
                Err(_) => {
                    tracing::debug!(checkout = %path.display(), "steward activity git scan timed out");
                    None
                }
            }
        });
    }
    let mut scanned = Vec::new();
    while let Some(result) = set.join_next().await {
        if let Ok(Some(entry)) = result {
            scanned.push(entry);
        }
    }
    scanned.sort_by_key(|(index, _)| *index);
    scanned.into_iter().map(|(_, item)| item).collect()
}

fn collect_uncommitted(
    scanned: &[ScannedCheckout],
    threshold_ms: i64,
    now: Timestamp,
    out: &mut Vec<DiscoveredProposal>,
) {
    for entry in scanned {
        if entry.group.any_busy
            || !entry.group.owner_has_turn
            || entry.snapshot.dirty_paths.is_empty()
        {
            continue;
        }
        let Some(owner) = &entry.group.owner else {
            continue;
        };
        if owner.organization.settled() || owner.organization.snoozed(now) {
            continue;
        }
        if now.saturating_sub(entry.group.owner_activity_at) < threshold_ms {
            continue;
        }
        let head_sha = entry.snapshot.head_sha.as_deref().unwrap_or("initial");
        let sample_paths = entry
            .snapshot
            .dirty_paths
            .iter()
            .take(UNCOMMITTED_SAMPLE_PATHS)
            .cloned()
            .collect();
        let dirty_files = u32::try_from(entry.snapshot.dirty_paths.len()).unwrap_or(u32::MAX);
        out.push(DiscoveredProposal {
            fingerprint: format!("uncommitted:{}:{head_sha}", owner.thread_id),
            action_kind: ProposalActionKind::ReviewUncommittedThread,
            payload: ProposalPayload::UncommittedThread {
                thread_id: owner.thread_id.clone(),
                thread_title: owner.title.clone(),
                branch: entry
                    .snapshot
                    .branch
                    .clone()
                    .or_else(|| owner.branch.clone()),
                worktree_path: owner.worktree_path.clone(),
                dirty_files,
                insertions: entry.snapshot.working_tree.insertions,
                deletions: entry.snapshot.working_tree.deletions,
                idle_minutes: minutes_elapsed(now, entry.group.owner_activity_at),
                sample_paths,
            },
        });
    }
}

fn collect_file_overlaps(
    scanned: &[ScannedCheckout],
    now: Timestamp,
    out: &mut Vec<DiscoveredProposal>,
) {
    let mut participants: Vec<(&ThreadSummary, BTreeSet<String>)> = Vec::new();
    for entry in scanned {
        let Some(owner) = &entry.group.owner else {
            continue;
        };
        if owner.organization.settled() || owner.organization.snoozed(now) {
            continue;
        }
        let mut touched: BTreeSet<String> = entry.snapshot.dirty_paths.iter().cloned().collect();
        touched.extend(entry.branch_paths.iter().cloned());
        if !touched.is_empty() {
            participants.push((owner, touched));
        }
    }
    if participants.len() < 2 {
        return;
    }
    let mut by_path: BTreeMap<String, BTreeSet<usize>> = BTreeMap::new();
    for (idx, (_, touched)) in participants.iter().enumerate() {
        for path in touched {
            by_path.entry(path.clone()).or_default().insert(idx);
        }
    }
    let mut by_thread_set: BTreeMap<Vec<String>, BTreeSet<String>> = BTreeMap::new();
    let mut refs_by_id: HashMap<String, OverlappingThreadRef> = HashMap::new();
    for (path, indices) in by_path {
        if indices.len() < 2 {
            continue;
        }
        let mut ids = BTreeSet::new();
        for idx in indices {
            let thread = participants[idx].0;
            let raw = thread.thread_id.as_str().to_owned();
            refs_by_id
                .entry(raw.clone())
                .or_insert_with(|| OverlappingThreadRef {
                    thread_id: thread.thread_id.clone(),
                    thread_title: thread.title.clone(),
                    branch: thread.branch.clone(),
                });
            ids.insert(raw);
        }
        if ids.len() >= 2 {
            let key: Vec<String> = ids.into_iter().collect();
            by_thread_set.entry(key).or_default().insert(path);
        }
    }
    for (thread_ids, overlapping_paths) in by_thread_set {
        let total_overlap_files = u32::try_from(overlapping_paths.len()).unwrap_or(u32::MAX);
        let paths = overlapping_paths
            .into_iter()
            .take(FILE_OVERLAP_SAMPLE_PATHS)
            .collect();
        let threads = thread_ids
            .iter()
            .filter_map(|id| refs_by_id.get(id).cloned())
            .collect();
        out.push(DiscoveredProposal {
            fingerprint: format!("file_overlap:{}", thread_ids.join(",")),
            action_kind: ProposalActionKind::ResolveFileOverlap,
            payload: ProposalPayload::FileOverlap {
                paths,
                total_overlap_files,
                threads,
            },
        });
    }
}

fn collect_unpushed_branches(
    scanned: &[ScannedCheckout],
    threshold_ms: i64,
    now: Timestamp,
    out: &mut Vec<DiscoveredProposal>,
) {
    for entry in scanned {
        if entry.group.any_busy
            || !entry.snapshot.has_primary_remote
            || entry.snapshot.is_default_ref
            || entry.snapshot.ahead == 0
        {
            continue;
        }
        let Some(branch) = &entry.snapshot.branch else {
            continue;
        };
        let Some(owner) = &entry.group.owner else {
            continue;
        };
        if owner.organization.settled() || owner.organization.snoozed(now) {
            continue;
        }
        if now.saturating_sub(entry.group.owner_activity_at) < threshold_ms {
            continue;
        }
        let head_sha = entry.snapshot.head_sha.as_deref().unwrap_or("initial");
        out.push(DiscoveredProposal {
            fingerprint: format!("unpushed:{}:{branch}:{head_sha}", owner.thread_id),
            action_kind: ProposalActionKind::PublishUnpushedBranch,
            payload: ProposalPayload::UnpushedBranch {
                thread_id: owner.thread_id.clone(),
                thread_title: owner.title.clone(),
                branch: branch.clone(),
                worktree_path: owner.worktree_path.clone(),
                ahead_commits: entry.snapshot.ahead,
                has_upstream: entry.snapshot.has_upstream,
                idle_minutes: minutes_elapsed(now, entry.group.owner_activity_at),
            },
        });
    }
}

fn collect_stalled_threads(
    engine: &Engine,
    threads: &[ThreadSummary],
    latest_turns: &HashMap<ThreadId, LatestTurnInfo>,
    threshold_ms: i64,
    now: Timestamp,
    out: &mut Vec<DiscoveredProposal>,
) {
    let mut permissions_by_thread: HashMap<ThreadId, PendingPermission> = HashMap::new();
    for permission in engine.store().pending_permissions().unwrap_or_default() {
        permissions_by_thread
            .entry(permission.thread_id.clone())
            .or_insert(permission);
    }
    for thread in threads {
        if thread.organization.settled() || thread.organization.snoozed(now) {
            continue;
        }
        let stalled = if let Some(permission) = permissions_by_thread.get(&thread.thread_id) {
            (now.saturating_sub(permission.created_at) >= threshold_ms).then(|| {
                (
                    StalledReason::WaitingApproval,
                    permission.request_id.as_str().to_owned(),
                    permission.created_at,
                )
            })
        } else if let Some(pending) = &thread.pending_request
            && pending.kind == PendingRequestKind::Question
        {
            (now.saturating_sub(pending.created_at) >= threshold_ms).then(|| {
                (
                    StalledReason::WaitingQuestion,
                    pending.request_id.as_str().to_owned(),
                    pending.created_at,
                )
            })
        } else if thread.status == ThreadStatus::Failed
            && thread
                .organization
                .last_visited_at
                .is_none_or(|visited| visited < thread.updated_at)
        {
            let turn = latest_turns.get(&thread.thread_id);
            let failed_at = turn.and_then(|t| t.ended_at).unwrap_or(thread.updated_at);
            let turn_or_thread_id = turn
                .map(|t| t.turn_id.as_str())
                .unwrap_or(thread.thread_id.as_str())
                .to_owned();
            (now.saturating_sub(failed_at) >= threshold_ms).then_some((
                StalledReason::FailedTurn,
                turn_or_thread_id,
                failed_at,
            ))
        } else {
            None
        };
        let Some((reason, target_id, since)) = stalled else {
            continue;
        };
        out.push(DiscoveredProposal {
            fingerprint: format!(
                "stalled:{}:{}:{target_id}",
                thread.thread_id,
                reason.as_str()
            ),
            action_kind: ProposalActionKind::ResumeStalledThread,
            payload: ProposalPayload::StalledThread {
                thread_id: thread.thread_id.clone(),
                thread_title: thread.title.clone(),
                reason,
                stalled_minutes: minutes_elapsed(now, since),
            },
        });
    }
}

pub(super) async fn collect_activity_batch(
    engine: &Engine,
    project: &ProjectSummary,
    record: &StewardRecord,
    now: Timestamp,
) -> DiscoveryBatch {
    let watch_uncommitted = record
        .watch_categories
        .contains(&StewardWatchCategory::UncommittedThreads);
    let watch_overlaps = record
        .watch_categories
        .contains(&StewardWatchCategory::FileOverlaps);
    let watch_unpushed = record
        .watch_categories
        .contains(&StewardWatchCategory::UnpushedBranches);
    let watch_stalled = record
        .watch_categories
        .contains(&StewardWatchCategory::StalledThreads);

    let mut batch = DiscoveryBatch {
        items: Vec::new(),
        reconcile_prefixes: vec!["uncommitted:", "file_overlap:", "unpushed:", "stalled:"],
    };
    if !watch_uncommitted && !watch_overlaps && !watch_unpushed && !watch_stalled {
        return batch;
    }

    let threads = active_project_threads(engine, &project.project_id, record);
    let latest_turns = engine
        .store()
        .latest_turns_in_project(&project.project_id)
        .unwrap_or_default();

    if watch_uncommitted || watch_overlaps || watch_unpushed {
        let groups = build_checkout_groups(engine, project, &threads, &latest_turns);
        let scanned = scan_checkout_groups(engine, groups, watch_overlaps).await;
        let idle_ms = idle_threshold_ms(record);
        if watch_uncommitted {
            collect_uncommitted(&scanned, idle_ms, now, &mut batch.items);
        }
        if watch_overlaps {
            collect_file_overlaps(&scanned, now, &mut batch.items);
        }
        if watch_unpushed {
            collect_unpushed_branches(&scanned, idle_ms, now, &mut batch.items);
        }
    }

    if watch_stalled {
        let stalled_ms = stalled_threshold_ms(record);
        collect_stalled_threads(
            engine,
            &threads,
            &latest_turns,
            stalled_ms,
            now,
            &mut batch.items,
        );
    }

    batch
}
