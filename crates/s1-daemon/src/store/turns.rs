use std::collections::HashMap;

use super::*;

#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct LatestTurnInfo {
    pub turn_id: TurnId,
    pub started_at: Timestamp,
    pub ended_at: Option<Timestamp>,
    pub stop_reason: Option<StopReason>,
}

impl Store {
    pub fn usage_buckets(
        &self,
        since: Timestamp,
    ) -> StoreResult<Vec<s1_protocol::ops::UsageBucket>> {
        let mut summary = crate::usage::logs::Summary::new(since, None);
        self.add_usage(since, |at, agent, model, _, usage| {
            let estimate = crate::usage::pricing::Estimate {
                cost: usage.reported_cost_nanos,
                cache_savings: None,
            };
            summary.add(
                at,
                &agent,
                model.as_deref(),
                &usage,
                estimate,
                crate::usage::logs::Tally::Full,
            );
        })?;
        Ok(summary.finish().buckets)
    }

    pub(crate) fn add_usage(
        &self,
        since: Timestamp,
        mut add: impl FnMut(Timestamp, String, Option<String>, String, Usage),
    ) -> StoreResult<()> {
        let conn = self.conn.locked();
        let mut stmt = conn.prepare(
            "SELECT t.started_at, COALESCE(t.agent_id, th.agent_id), t.model_id,
                t.input_tokens, t.output_tokens, t.cache_read_tokens, t.cache_write_tokens,
                t.cache_write_1h_tokens, t.stream_ms, t.cost_nanos, t.thread_id
             FROM turns t JOIN threads th ON th.thread_id = t.thread_id
             WHERE t.started_at >= ?1 AND t.ended_at IS NOT NULL
               AND (t.input_tokens IS NOT NULL OR t.output_tokens IS NOT NULL OR t.cost_nanos IS NOT NULL)",
        )?;
        let mut rows = stmt.query([since])?;
        while let Some(row) = rows.next()? {
            let number = |i| -> rusqlite::Result<Option<u64>> {
                Ok(row
                    .get::<_, Option<i64>>(i)?
                    .and_then(|v| u64::try_from(v).ok()))
            };
            add(
                row.get(0)?,
                row.get(1)?,
                row.get(2)?,
                row.get(10)?,
                Usage {
                    input_tokens: number(3)?,
                    output_tokens: number(4)?,
                    cache_read_tokens: number(5)?,
                    cache_write_tokens: number(6)?,
                    cache_write_1h_tokens: number(7)?,
                    stream_ms: number(8)?,
                    reported_cost_nanos: number(9)?,
                    ..Usage::default()
                },
            );
        }
        Ok(())
    }

    pub fn start_turn(
        &self,
        thread: &ThreadId,
        turn: &TurnId,
        trigger: TurnTrigger,
        at: Timestamp,
    ) -> StoreResult<()> {
        self.conn.locked().execute(
            "INSERT INTO turns (turn_id, thread_id, trigger, started_at, agent_id, model_id)
             VALUES (?1, ?2, ?3, ?4, (SELECT agent_id FROM threads WHERE thread_id = ?2),
                     (SELECT model_id FROM threads WHERE thread_id = ?2))",
            params![turn.as_str(), thread.as_str(), trigger.as_str(), at],
        )?;
        Ok(())
    }

    pub fn record_turn_request(
        &self,
        turn: &TurnId,
        fresh_context: bool,
        output_schema: Option<&serde_json::Value>,
    ) -> StoreResult<()> {
        self.conn.locked().execute(
            "UPDATE turns SET fresh_context = ?2, output_schema = ?3 WHERE turn_id = ?1",
            params![
                turn.as_str(),
                fresh_context,
                output_schema.map(serde_json::Value::to_string)
            ],
        )?;
        Ok(())
    }

    pub fn submit_output(
        &self,
        turn: &TurnId,
        output: &serde_json::Value,
        at: Timestamp,
    ) -> StoreResult<()> {
        self.conn.locked().execute(
            "UPDATE turns SET output_json = ?2, output_submitted_at = ?3 WHERE turn_id = ?1",
            params![turn.as_str(), output.to_string(), at],
        )?;
        Ok(())
    }

    pub fn end_turn(
        &self,
        turn: &TurnId,
        stop: StopReason,
        usage: Usage,
        at: Timestamp,
    ) -> StoreResult<()> {
        let conn = self.conn.locked();
        let selected_model = conn
            .query_row(
                "SELECT model_id FROM turns WHERE turn_id = ?1",
                [turn.as_str()],
                |row| row.get::<_, Option<String>>(0),
            )
            .optional()?
            .flatten();
        let model = usage.model_id.as_deref().or(selected_model.as_deref());
        let cost = usage.reported_cost_nanos;
        conn.execute(
            "UPDATE turns SET stop_reason = ?2, input_tokens = ?3, output_tokens = ?4, ended_at = ?5,
                context_tokens = ?6, context_window = ?7, stream_ms = ?8, model_id = ?9,
                cache_read_tokens = ?10, cache_write_tokens = ?11, cache_write_1h_tokens = ?12,
                cost_nanos = ?13
             WHERE turn_id = ?1",
            params![
                turn.as_str(),
                stop.as_str(),
                usage.input_tokens.map(|v| v as i64),
                usage.output_tokens.map(|v| v as i64),
                at,
                usage.context_tokens.map(|v| v as i64),
                usage.context_window.map(|v| v as i64),
                usage.stream_ms.map(|v| v as i64),
                model,
                usage.cache_read_tokens.map(|v| v as i64),
                usage.cache_write_tokens.map(|v| v as i64),
                usage.cache_write_1h_tokens.map(|v| v as i64),
                cost.and_then(|v| i64::try_from(v).ok()),
            ],
        )?;
        Ok(())
    }

    pub fn last_run(&self, thread: &ThreadId) -> StoreResult<Option<TurnId>> {
        Ok(self.runs(thread)?.last().map(|run| run.turn_id.clone()))
    }

    pub fn runs(&self, thread: &ThreadId) -> StoreResult<Vec<RunRow>> {
        row::list(
            &self.conn.locked(),
            "SELECT turn_id, stop_reason, started_at, ended_at, fresh_context, output_schema,
                 output_json FROM turns
             WHERE thread_id = ?1 AND rolled_back_at IS NULL ORDER BY started_at ASC, rowid ASC",
            params![thread.as_str()],
            |r| {
                Ok(RunRow {
                    turn_id: r.id(0)?,
                    stop_reason: r.parsed_opt(1, StopReason::parse)?,
                    started_at: r.get(2)?,
                    ended_at: r.get(3)?,
                    fresh_context: r.get(4)?,
                    output_schema: r.json_opt(5)?,
                    output: r.json_opt(6)?,
                })
            },
        )
    }

    pub fn turns_for(&self, thread: &ThreadId, items: &[Item]) -> StoreResult<Vec<TurnSummary>> {
        let mut ids: Vec<&str> = items.iter().map(|i| i.turn_id.as_str()).collect();
        ids.sort_unstable();
        ids.dedup();
        let conn = self.conn.locked();
        let mut stmt = conn.prepare(
            "SELECT t.turn_id, t.trigger, t.started_at, t.ended_at, t.context_tokens, t.context_window,
                t.output_tokens, t.stream_ms,
                (SELECT c.files_json FROM checkpoints c
                 WHERE c.thread_id = t.thread_id AND c.turn_id = t.turn_id AND c.status = 'ready')
             FROM turns t
             WHERE t.thread_id = ?1 AND t.turn_id = ?2",
        )?;
        let mut out = Vec::new();
        for id in ids {
            let row = stmt
                .query_row(params![thread.as_str(), id], turn_summary_from_row)
                .optional()?;
            if let Some((mut summary, files)) = row {
                summary.checkpoint_files =
                    files.map(|json| serde_json::from_str(&json)).transpose()?;
                out.push(summary);
            }
        }
        out.sort_by_key(|t| t.started_at);
        Ok(out)
    }

    pub(crate) fn latest_turns_in_project(
        &self,
        project_id: &ProjectId,
    ) -> StoreResult<HashMap<ThreadId, LatestTurnInfo>> {
        let conn = self.conn.locked();
        let mut stmt = conn.prepare(
            "SELECT thread_id, turn_id, started_at, ended_at, stop_reason
             FROM (
                 SELECT t.thread_id, t.turn_id, t.started_at, t.ended_at, t.stop_reason,
                        ROW_NUMBER() OVER (
                            PARTITION BY t.thread_id
                            ORDER BY t.started_at DESC, t.rowid DESC
                        ) AS rn
                 FROM turns t
                 JOIN threads th ON th.thread_id = t.thread_id
                 WHERE th.project_id = ?1 AND t.rolled_back_at IS NULL
             )
             WHERE rn = 1",
        )?;
        let mut rows = stmt.query([project_id.as_str()])?;
        let mut out = HashMap::new();
        while let Some(row) = rows.next()? {
            let thread_id: ThreadId = row.id(0)?;
            let info = LatestTurnInfo {
                turn_id: row.id(1)?,
                started_at: row.get(2)?,
                ended_at: row.get(3)?,
                stop_reason: row.parsed_opt(4, StopReason::parse)?,
            };
            out.insert(thread_id, info);
        }
        Ok(out)
    }
}

fn turn_summary_from_row(r: &Row<'_>) -> rusqlite::Result<(TurnSummary, Option<String>)> {
    let count = |index| -> rusqlite::Result<Option<u64>> {
        Ok(r.get::<_, Option<i64>>(index)?.map(|v| v.max(0) as u64))
    };
    let summary = TurnSummary {
        turn_id: r.id(0)?,
        trigger: r.parsed(1, TurnTrigger::parse)?,
        started_at: r.get(2)?,
        ended_at: r.get(3)?,
        context_tokens: count(4)?,
        context_window: count(5)?,
        output_tokens: count(6)?,
        stream_ms: count(7)?,
        checkpoint_files: None,
    };
    Ok((summary, r.get(8)?))
}
