use super::*;

pub(super) struct BudgetCheckout {
    pub(super) path: PathBuf,
    activity: i64,
    pub(super) usage: Option<DiskUsage>,
}

pub(super) fn budget_bytes(entries: &[BudgetCheckout]) -> u64 {
    entries
        .iter()
        .filter_map(|entry| entry.usage)
        .fold(0, |total, usage| total.saturating_add(usage.allocated))
}

impl Engine {
    pub(super) async fn budget_inventory(&self) -> Result<Vec<BudgetCheckout>, RpcError> {
        let mut checkouts = Vec::new();
        for (path, candidate) in self.worktree_candidates().await? {
            let Some(project) = candidate.project.as_ref() else {
                continue;
            };
            let Some(provision) = self.store().worktree_provision(&path)? else {
                continue;
            };
            let Ok(common) = worktree::common_dir(Path::new(&project.workspace_root)).await else {
                continue;
            };
            if registration(&path, &common, &provision.identity).is_none() {
                continue;
            }
            let usage = self.worktree_sizes.get(&path, true).await;
            checkouts.push(BudgetCheckout {
                path,
                activity: candidate_activity(&candidate).unwrap_or(0),
                usage,
            });
        }
        checkouts.sort_by_key(|entry| entry.activity);
        Ok(checkouts)
    }

    pub(super) async fn enforce_storage_budget(
        &self,
        limit_gb: u32,
        report: &mut WorktreeCleanupReport,
    ) -> Result<BTreeSet<PathBuf>, RpcError> {
        let limit = u64::from(limit_gb) * 1_000_000_000;
        let initial = self.budget_inventory().await?;
        let mut total = budget_bytes(&initial);
        let mut attempted = BTreeSet::new();
        let mut blocked = Vec::new();
        if total > limit {
            for entry in &initial {
                if total <= limit
                    || self.settings().worktree_cleanup.storage_budget_gb != Some(limit_gb)
                {
                    break;
                }
                if entry
                    .usage
                    .is_none_or(|usage| usage.reclaimable.unwrap_or(0) == 0)
                {
                    continue;
                }
                let cache = self
                    .clear_cache_path(&entry.path, CacheAuthorization::Budget(limit_gb))
                    .await?;
                total = total.saturating_sub(cache.recovered_bytes);
                if let Some(reason) = cache.reason
                    && !blocked.contains(&reason)
                {
                    blocked.push(reason);
                }
                push_cache_entry(&mut report.caches, cache);
            }
            let remaining = self.budget_inventory().await?;
            total = budget_bytes(&remaining);
            for entry in remaining {
                if total <= limit
                    || self.settings().worktree_cleanup.storage_budget_gb != Some(limit_gb)
                {
                    break;
                }
                let Some(usage) = entry.usage else {
                    continue;
                };
                if usage.allocated == 0 {
                    continue;
                }
                let outcome = self
                    .try_worktree_removal(&entry.path, RemovalIntent::Budget(limit_gb))
                    .await?;
                if outcome.outcome == WorktreeRemovalOutcome::Removed {
                    total = total.saturating_sub(usage.allocated);
                }
                if let Some(reason) = outcome.reason
                    && !blocked.contains(&reason)
                {
                    blocked.push(reason);
                }
                attempted.insert(entry.path);
                report.entries.push(outcome);
            }
        }
        report.budget = Some(WorktreeBudgetReport {
            limit_bytes: limit,
            remaining_bytes: total,
            unknown_entries: 0,
            met: false,
            blocked,
        });
        Ok(attempted)
    }
}
