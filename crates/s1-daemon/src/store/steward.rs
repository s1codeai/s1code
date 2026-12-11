use std::collections::BTreeSet;

use rusqlite::{OptionalExtension, Row, params};
use s1_protocol::ids::{ProjectId, ProposalId, ThreadId};
use s1_protocol::model::Timestamp;
use s1_protocol::steward::{
    DEFAULT_IDLE_THRESHOLD_MINUTES, DEFAULT_PATROL_INTERVAL_MINUTES, IssueTriage, Proposal,
    ProposalActionKind, ProposalPayload, ProposalStatus, StewardBriefingMode, StewardDigest,
    StewardRecord, StewardStatus,
};

use super::row::RowExt;
use super::{Store, StoreError, StoreResult};
use crate::sync::LockExt;

const STEWARD_SELECT: &str = "SELECT s.project_id, s.enabled, s.agent_id, s.patrol_interval_minutes,
    s.weekdays_json, s.triage_enabled, s.auto_approve_json, s.thread_id,
    s.last_patrol_at, s.next_patrol_at, s.last_digest_at, s.last_digest_json,
    s.status,
    (SELECT COUNT(*) FROM steward_proposals p WHERE p.project_id = s.project_id AND p.status = 'open'),
    s.updated_at,
    s.instruction, s.watch_categories_json, s.idle_threshold_minutes,
    s.report_schedule_json, s.timezone, s.next_report_at,
    s.last_report_scheduled_for, s.last_reported_digest_hash, s.briefing_mode
    FROM project_stewards s";

const PROPOSAL_SELECT: &str =
    "SELECT proposal_id, project_id, fingerprint, action_kind, payload_json,
    status, snoozed_until, child_thread_id, error_code, first_seen_at, last_seen_at, updated_at
    FROM steward_proposals";

#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct StoredSteward {
    pub record: StewardRecord,
    pub last_digest: Option<StewardDigest>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct DiscoveredProposal {
    pub fingerprint: String,
    pub action_kind: ProposalActionKind,
    pub payload: ProposalPayload,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum UpsertProposalOutcome {
    Created,
    Reopened,
    Updated,
    Suppressed,
}

fn steward_from_row(row: &Row<'_>) -> rusqlite::Result<StoredSteward> {
    let enabled: i64 = row.get(1)?;
    let interval: i64 = row.get(3)?;
    let triage_enabled: i64 = row.get(5)?;
    let open_count: i64 = row.get(13)?;
    let idle_threshold: i64 = row.get(17)?;
    Ok(StoredSteward {
        record: StewardRecord {
            project_id: row.id(0)?,
            enabled: enabled != 0,
            agent_id: row.get(2)?,
            patrol_interval_minutes: u32::try_from(interval)
                .unwrap_or(DEFAULT_PATROL_INTERVAL_MINUTES),
            weekdays: row.json(4)?,
            triage_enabled: triage_enabled != 0,
            auto_approve: row.json(6)?,
            thread_id: row.id_opt(7)?,
            last_patrol_at: row.get(8)?,
            next_patrol_at: row.get(9)?,
            last_digest_at: row.get(10)?,
            status: row.parsed(12, StewardStatus::parse)?,
            open_proposal_count: u32::try_from(open_count).unwrap_or(0),
            updated_at: row.get(14)?,
            instruction: row.get(15)?,
            watch_categories: row.json(16)?,
            idle_threshold_minutes: u32::try_from(idle_threshold)
                .unwrap_or(DEFAULT_IDLE_THRESHOLD_MINUTES),
            report_schedule: row.json_opt(18)?,
            timezone: row.get(19)?,
            next_report_at: row.get(20)?,
            last_report_scheduled_for: row.get(21)?,
            last_reported_digest_hash: row.get(22)?,
            briefing_mode: row.parsed(23, StewardBriefingMode::parse)?,
        },
        last_digest: row.json_opt(11)?,
    })
}

fn proposal_from_row(row: &Row<'_>) -> rusqlite::Result<Proposal> {
    Ok(Proposal {
        proposal_id: row.id(0)?,
        project_id: row.id(1)?,
        fingerprint: row.get(2)?,
        action_kind: row.parsed(3, ProposalActionKind::parse)?,
        payload: row.json(4)?,
        status: row.parsed(5, ProposalStatus::parse)?,
        snoozed_until: row.get(6)?,
        child_thread_id: row.id_opt(7)?,
        error_code: row.get(8)?,
        first_seen_at: row.get(9)?,
        last_seen_at: row.get(10)?,
        updated_at: row.get(11)?,
    })
}

fn merge_existing_triage(existing: &ProposalPayload, incoming: ProposalPayload) -> ProposalPayload {
    if let (
        ProposalPayload::NewIssue {
            triage: Some(triage),
            ..
        },
        ProposalPayload::NewIssue {
            issue_number,
            title,
            url,
            labels,
            triage: None,
        },
    ) = (existing, &incoming)
    {
        return ProposalPayload::NewIssue {
            issue_number: *issue_number,
            title: title.clone(),
            url: url.clone(),
            labels: labels.clone(),
            triage: Some(triage.clone()),
        };
    }
    incoming
}

fn insert_new_proposal(
    tx: &rusqlite::Transaction<'_>,
    project_id: &ProjectId,
    item: &DiscoveredProposal,
    now: Timestamp,
) -> StoreResult<ProposalId> {
    let proposal_id = ProposalId::new();
    let payload_json = serde_json::to_string(&item.payload)?;
    tx.execute(
        "INSERT INTO steward_proposals (
            proposal_id, project_id, fingerprint, action_kind, payload_json,
            status, snoozed_until, child_thread_id, error_code,
            first_seen_at, last_seen_at, updated_at
         ) VALUES (?1, ?2, ?3, ?4, ?5, ?6, NULL, NULL, NULL, ?7, ?7, ?7)",
        params![
            proposal_id.as_str(),
            project_id.as_str(),
            item.fingerprint,
            item.action_kind.as_str(),
            payload_json,
            ProposalStatus::Open.as_str(),
            now,
        ],
    )?;
    Ok(proposal_id)
}

fn next_proposal_transition(
    prev: &Proposal,
    now: Timestamp,
) -> (
    ProposalStatus,
    Option<Timestamp>,
    Option<ThreadId>,
    Option<String>,
    UpsertProposalOutcome,
) {
    match prev.status {
        ProposalStatus::Dismissed => (
            ProposalStatus::Dismissed,
            None,
            prev.child_thread_id.clone(),
            prev.error_code.clone(),
            UpsertProposalOutcome::Suppressed,
        ),
        ProposalStatus::Snoozed => {
            if prev.snoozed_until.is_some_and(|until| until > now) {
                (
                    ProposalStatus::Snoozed,
                    prev.snoozed_until,
                    prev.child_thread_id.clone(),
                    prev.error_code.clone(),
                    UpsertProposalOutcome::Suppressed,
                )
            } else {
                (
                    ProposalStatus::Open,
                    None,
                    None,
                    None,
                    UpsertProposalOutcome::Reopened,
                )
            }
        }
        ProposalStatus::Resolved => (
            ProposalStatus::Open,
            None,
            None,
            None,
            UpsertProposalOutcome::Reopened,
        ),
        ProposalStatus::Executed | ProposalStatus::AutoExecuted => (
            prev.status,
            None,
            prev.child_thread_id.clone(),
            prev.error_code.clone(),
            UpsertProposalOutcome::Suppressed,
        ),
        ProposalStatus::Open | ProposalStatus::Executing | ProposalStatus::Failed => (
            prev.status,
            prev.snoozed_until,
            prev.child_thread_id.clone(),
            prev.error_code.clone(),
            UpsertProposalOutcome::Updated,
        ),
    }
}

fn update_existing_proposal(
    tx: &rusqlite::Transaction<'_>,
    prev: Proposal,
    item: &DiscoveredProposal,
    now: Timestamp,
) -> StoreResult<(ProposalId, UpsertProposalOutcome)> {
    let merged_payload = merge_existing_triage(&prev.payload, item.payload.clone());
    let payload_json = serde_json::to_string(&merged_payload)?;
    let (next_status, next_snooze, next_child, next_error, outcome) =
        next_proposal_transition(&prev, now);
    let updated_at = if next_status != prev.status || merged_payload != prev.payload {
        now
    } else {
        prev.updated_at
    };
    tx.execute(
        "UPDATE steward_proposals SET
            action_kind = ?2,
            payload_json = ?3,
            status = ?4,
            snoozed_until = ?5,
            child_thread_id = ?6,
            error_code = ?7,
            last_seen_at = ?8,
            updated_at = ?9
         WHERE proposal_id = ?1",
        params![
            prev.proposal_id.as_str(),
            item.action_kind.as_str(),
            payload_json,
            next_status.as_str(),
            next_snooze,
            next_child.as_ref().map(ThreadId::as_str),
            next_error,
            now,
            updated_at,
        ],
    )?;
    Ok((prev.proposal_id, outcome))
}

impl Store {
    pub(crate) fn steward(&self, project_id: &ProjectId) -> StoreResult<Option<StoredSteward>> {
        Ok(self
            .conn
            .locked()
            .query_row(
                &format!("{STEWARD_SELECT} WHERE s.project_id = ?1"),
                [project_id.as_str()],
                steward_from_row,
            )
            .optional()?)
    }

    pub(crate) fn ensure_steward(
        &self,
        project_id: &ProjectId,
        now: Timestamp,
    ) -> StoreResult<StoredSteward> {
        if let Some(existing) = self.steward(project_id)? {
            return Ok(existing);
        }
        self.project(project_id)?;
        let default = StewardRecord::disabled(project_id.clone(), now);
        self.upsert_steward(&default, None)
    }

    pub(crate) fn upsert_steward(
        &self,
        record: &StewardRecord,
        last_digest: Option<&StewardDigest>,
    ) -> StoreResult<StoredSteward> {
        let weekdays_json = serde_json::to_string(&record.weekdays)?;
        let auto_approve_json = serde_json::to_string(&record.auto_approve)?;
        let digest_json = last_digest.map(serde_json::to_string).transpose()?;
        let watch_categories_json = serde_json::to_string(&record.watch_categories)?;
        let report_schedule_json = record
            .report_schedule
            .as_ref()
            .map(serde_json::to_string)
            .transpose()?;
        self.conn.locked().execute(
            "INSERT INTO project_stewards (
                project_id, enabled, agent_id, patrol_interval_minutes, weekdays_json,
                triage_enabled, auto_approve_json, thread_id, last_patrol_at,
                next_patrol_at, last_digest_at, last_digest_json, status, updated_at,
                instruction, watch_categories_json, idle_threshold_minutes,
                report_schedule_json, timezone, next_report_at,
                last_report_scheduled_for, last_reported_digest_hash, briefing_mode
             ) VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?11, ?12, ?13, ?14,
                       ?15, ?16, ?17, ?18, ?19, ?20, ?21, ?22, ?23)
             ON CONFLICT(project_id) DO UPDATE SET
                enabled = excluded.enabled,
                agent_id = excluded.agent_id,
                patrol_interval_minutes = excluded.patrol_interval_minutes,
                weekdays_json = excluded.weekdays_json,
                triage_enabled = excluded.triage_enabled,
                auto_approve_json = excluded.auto_approve_json,
                thread_id = excluded.thread_id,
                last_patrol_at = excluded.last_patrol_at,
                next_patrol_at = excluded.next_patrol_at,
                last_digest_at = excluded.last_digest_at,
                last_digest_json = excluded.last_digest_json,
                status = excluded.status,
                updated_at = excluded.updated_at,
                instruction = excluded.instruction,
                watch_categories_json = excluded.watch_categories_json,
                idle_threshold_minutes = excluded.idle_threshold_minutes,
                report_schedule_json = excluded.report_schedule_json,
                timezone = excluded.timezone,
                next_report_at = excluded.next_report_at,
                last_report_scheduled_for = excluded.last_report_scheduled_for,
                last_reported_digest_hash = excluded.last_reported_digest_hash,
                briefing_mode = excluded.briefing_mode",
            params![
                record.project_id.as_str(),
                i64::from(record.enabled),
                record.agent_id,
                i64::from(record.patrol_interval_minutes),
                weekdays_json,
                i64::from(record.triage_enabled),
                auto_approve_json,
                record.thread_id.as_ref().map(ThreadId::as_str),
                record.last_patrol_at,
                record.next_patrol_at,
                record.last_digest_at,
                digest_json,
                record.status.as_str(),
                record.updated_at,
                record.instruction,
                watch_categories_json,
                i64::from(record.idle_threshold_minutes),
                report_schedule_json,
                record.timezone,
                record.next_report_at,
                record.last_report_scheduled_for,
                record.last_reported_digest_hash,
                record.briefing_mode.as_str(),
            ],
        )?;
        self.steward(&record.project_id)?
            .ok_or(StoreError::NotFound("steward"))
    }

    pub(crate) fn list_stewards(&self) -> StoreResult<Vec<StoredSteward>> {
        super::row::list(
            &self.conn.locked(),
            &format!("{STEWARD_SELECT} ORDER BY s.project_id"),
            [],
            steward_from_row,
        )
    }

    pub(crate) fn list_due_stewards(&self, now: Timestamp) -> StoreResult<Vec<StoredSteward>> {
        super::row::list(
            &self.conn.locked(),
            &format!(
                "{STEWARD_SELECT} WHERE s.enabled = 1 AND (s.next_patrol_at IS NULL OR s.next_patrol_at <= ?1) ORDER BY s.project_id"
            ),
            [now],
            steward_from_row,
        )
    }

    pub(crate) fn list_due_steward_reports(
        &self,
        now: Timestamp,
    ) -> StoreResult<Vec<StoredSteward>> {
        super::row::list(
            &self.conn.locked(),
            &format!(
                "{STEWARD_SELECT} WHERE s.enabled = 1 AND s.report_schedule_json IS NOT NULL AND s.next_report_at IS NOT NULL AND s.next_report_at <= ?1 ORDER BY s.project_id"
            ),
            [now],
            steward_from_row,
        )
    }

    pub(crate) fn list_stewards_with_report_schedule(&self) -> StoreResult<Vec<StoredSteward>> {
        super::row::list(
            &self.conn.locked(),
            &format!(
                "{STEWARD_SELECT} WHERE s.enabled = 1 AND s.report_schedule_json IS NOT NULL ORDER BY s.project_id"
            ),
            [],
            steward_from_row,
        )
    }

    pub(crate) fn update_steward_report_state(
        &self,
        project_id: &ProjectId,
        next_report_at: Option<Option<Timestamp>>,
        last_report_scheduled_for: Option<Timestamp>,
        last_reported_digest_hash: Option<Option<&str>>,
        last_digest: Option<&StewardDigest>,
        now: Timestamp,
    ) -> StoreResult<StoredSteward> {
        let digest_json = last_digest.map(serde_json::to_string).transpose()?;
        let last_digest_at = last_digest.map(|digest| digest.generated_at);
        let update_next = next_report_at.is_some();
        let next_value = next_report_at.flatten();
        let update_hash = last_reported_digest_hash.is_some();
        let hash_value = last_reported_digest_hash.flatten();
        let changed = self.conn.locked().execute(
            "UPDATE project_stewards SET
                next_report_at = CASE WHEN ?2 THEN ?3 ELSE next_report_at END,
                last_report_scheduled_for = COALESCE(?4, last_report_scheduled_for),
                last_reported_digest_hash = CASE WHEN ?5 THEN ?6 ELSE last_reported_digest_hash END,
                last_digest_at = COALESCE(?7, last_digest_at),
                last_digest_json = COALESCE(?8, last_digest_json),
                updated_at = ?9
             WHERE project_id = ?1",
            params![
                project_id.as_str(),
                update_next,
                next_value,
                last_report_scheduled_for,
                update_hash,
                hash_value,
                last_digest_at,
                digest_json,
                now,
            ],
        )?;
        if changed == 0 {
            return Err(StoreError::NotFound("steward"));
        }
        self.steward(project_id)?
            .ok_or(StoreError::NotFound("steward"))
    }

    pub(crate) fn set_steward_next_report_after_rollback(
        &self,
        project_id: &ProjectId,
        next_report_at: Option<Timestamp>,
        now: Timestamp,
    ) -> StoreResult<Option<StoredSteward>> {
        let changed = self.conn.locked().execute(
            "UPDATE project_stewards SET next_report_at = ?2, updated_at = ?3
             WHERE project_id = ?1 AND enabled = 1",
            params![project_id.as_str(), next_report_at, now],
        )?;
        if changed == 0 {
            return Ok(None);
        }
        self.steward(project_id)
    }

    pub(crate) fn set_steward_thread(
        &self,
        project_id: &ProjectId,
        thread_id: Option<&ThreadId>,
        now: Timestamp,
    ) -> StoreResult<StoredSteward> {
        let changed = self.conn.locked().execute(
            "UPDATE project_stewards SET thread_id = ?2, updated_at = ?3 WHERE project_id = ?1",
            params![project_id.as_str(), thread_id.map(ThreadId::as_str), now],
        )?;
        if changed == 0 {
            return Err(StoreError::NotFound("steward"));
        }
        self.steward(project_id)?
            .ok_or(StoreError::NotFound("steward"))
    }

    pub(crate) fn is_steward_thread(
        &self,
        project_id: &ProjectId,
        thread_id: &ThreadId,
    ) -> StoreResult<bool> {
        let stored = self.steward(project_id)?;
        Ok(stored.is_some_and(|s| s.record.thread_id.as_ref() == Some(thread_id)))
    }

    pub fn proposal(&self, proposal_id: &ProposalId) -> StoreResult<Proposal> {
        self.conn
            .locked()
            .query_row(
                &format!("{PROPOSAL_SELECT} WHERE proposal_id = ?1"),
                [proposal_id.as_str()],
                proposal_from_row,
            )
            .optional()?
            .ok_or(StoreError::NotFound("proposal"))
    }

    pub fn list_proposals(&self, project_id: &ProjectId) -> StoreResult<Vec<Proposal>> {
        super::row::list(
            &self.conn.locked(),
            &format!(
                "{PROPOSAL_SELECT} WHERE project_id = ?1 ORDER BY updated_at DESC, first_seen_at DESC, proposal_id ASC"
            ),
            [project_id.as_str()],
            proposal_from_row,
        )
    }

    pub(crate) fn upsert_discovered_proposal(
        &self,
        project_id: &ProjectId,
        item: &DiscoveredProposal,
        now: Timestamp,
    ) -> StoreResult<(Proposal, UpsertProposalOutcome)> {
        let mut conn = self.conn.locked();
        let tx = conn.transaction()?;
        let existing = tx
            .query_row(
                &format!("{PROPOSAL_SELECT} WHERE project_id = ?1 AND fingerprint = ?2"),
                params![project_id.as_str(), item.fingerprint],
                proposal_from_row,
            )
            .optional()?;
        let (proposal_id, outcome) = match existing {
            None => (
                insert_new_proposal(&tx, project_id, item, now)?,
                UpsertProposalOutcome::Created,
            ),
            Some(prev) => update_existing_proposal(&tx, prev, item, now)?,
        };
        let row = tx.query_row(
            &format!("{PROPOSAL_SELECT} WHERE proposal_id = ?1"),
            [proposal_id.as_str()],
            proposal_from_row,
        )?;
        tx.commit()?;
        Ok((row, outcome))
    }

    pub(crate) fn reconcile_disappeared_proposals(
        &self,
        project_id: &ProjectId,
        seen_fingerprints: &BTreeSet<String>,
        prefixes: &[&str],
        now: Timestamp,
    ) -> StoreResult<Vec<Proposal>> {
        if prefixes.is_empty() {
            return Ok(Vec::new());
        }
        let mut conn = self.conn.locked();
        let tx = conn.transaction()?;
        let rows = super::row::list(
            &tx,
            &format!(
                "{PROPOSAL_SELECT} WHERE project_id = ?1 AND status IN ('open', 'snoozed', 'executed', 'auto_executed')"
            ),
            [project_id.as_str()],
            proposal_from_row,
        )?;
        let mut resolved = Vec::new();
        for mut row in rows {
            let in_scope = prefixes
                .iter()
                .any(|prefix| row.fingerprint.starts_with(prefix));
            if !in_scope || seen_fingerprints.contains(&row.fingerprint) {
                continue;
            }
            let was_active = matches!(row.status, ProposalStatus::Open | ProposalStatus::Snoozed);
            if !was_active && row.child_thread_id.is_some() {
                continue;
            }
            tx.execute(
                "UPDATE steward_proposals SET status = ?2, snoozed_until = NULL, updated_at = ?3 WHERE proposal_id = ?1",
                params![row.proposal_id.as_str(), ProposalStatus::Resolved.as_str(), now],
            )?;
            row.status = ProposalStatus::Resolved;
            row.snoozed_until = None;
            row.updated_at = now;
            if was_active {
                resolved.push(row);
            }
        }
        tx.commit()?;
        Ok(resolved)
    }

    pub(crate) fn update_proposal_state(
        &self,
        proposal_id: &ProposalId,
        status: ProposalStatus,
        snoozed_until: Option<Timestamp>,
        child_thread_id: Option<&ThreadId>,
        error_code: Option<&str>,
        now: Timestamp,
    ) -> StoreResult<Proposal> {
        let changed = self.conn.locked().execute(
            "UPDATE steward_proposals SET
                status = ?2,
                snoozed_until = ?3,
                child_thread_id = COALESCE(?4, child_thread_id),
                error_code = ?5,
                updated_at = ?6
             WHERE proposal_id = ?1",
            params![
                proposal_id.as_str(),
                status.as_str(),
                snoozed_until,
                child_thread_id.map(ThreadId::as_str),
                error_code,
                now,
            ],
        )?;
        if changed == 0 {
            return Err(StoreError::NotFound("proposal"));
        }
        self.proposal(proposal_id)
    }

    pub(crate) fn set_proposal_triage(
        &self,
        proposal_id: &ProposalId,
        triage: IssueTriage,
        now: Timestamp,
    ) -> StoreResult<Proposal> {
        let mut conn = self.conn.locked();
        let tx = conn.transaction()?;
        let mut proposal = tx
            .query_row(
                &format!("{PROPOSAL_SELECT} WHERE proposal_id = ?1"),
                [proposal_id.as_str()],
                proposal_from_row,
            )
            .optional()?
            .ok_or(StoreError::NotFound("proposal"))?;
        if let ProposalPayload::NewIssue { triage: slot, .. } = &mut proposal.payload {
            *slot = Some(triage);
        } else {
            return Err(StoreError::NotFound("proposal"));
        }
        let payload_json = serde_json::to_string(&proposal.payload)?;
        tx.execute(
            "UPDATE steward_proposals SET payload_json = ?2, updated_at = ?3 WHERE proposal_id = ?1",
            params![proposal_id.as_str(), payload_json, now],
        )?;
        proposal.updated_at = now;
        tx.commit()?;
        Ok(proposal)
    }
}
