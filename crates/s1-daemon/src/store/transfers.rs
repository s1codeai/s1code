use rusqlite::{Row, params};
use s1_protocol::ids::{ThreadId, TurnId};
use s1_protocol::model::{Actor, Timestamp};
use s1_protocol::task::{TransferKind, TransferStatus};

use super::row::{self, RowExt};
use super::{Store, StoreResult};

use crate::sync::LockExt;

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ContextTransfer {
    pub transfer_id: String,
    pub kind: TransferKind,
    pub source_thread_id: ThreadId,
    pub target_thread_id: ThreadId,
    pub source_run_id: Option<TurnId>,
    pub status: TransferStatus,
    pub error: Option<String>,
    pub created_by: Actor,
    pub created_at: Timestamp,
    pub updated_at: Timestamp,
}

impl ContextTransfer {
    pub(crate) fn pending(
        kind: TransferKind,
        source: &ThreadId,
        target: &ThreadId,
        source_run_id: Option<TurnId>,
        created_by: Actor,
        at: Timestamp,
    ) -> Self {
        Self {
            transfer_id: crate::mcp::context_transfer::transfer_id(kind, source, target),
            kind,
            source_thread_id: source.clone(),
            target_thread_id: target.clone(),
            source_run_id,
            status: TransferStatus::Pending,
            error: None,
            created_by,
            created_at: at,
            updated_at: at,
        }
    }
}

const COLUMNS: &str =
    "transfer_id, kind, source_thread_id, target_thread_id, source_run_id, status,
    error, created_by, created_at, updated_at";

fn read_transfer(row: &Row<'_>) -> rusqlite::Result<ContextTransfer> {
    Ok(ContextTransfer {
        transfer_id: row.get(0)?,
        kind: row.parsed(1, TransferKind::parse)?,
        source_thread_id: row.id(2)?,
        target_thread_id: row.id(3)?,
        source_run_id: row.id_opt(4)?,
        status: row.parsed(5, TransferStatus::parse)?,
        error: row.get(6)?,
        created_by: row.parsed(7, Actor::parse)?,
        created_at: row.get(8)?,
        updated_at: row.get(9)?,
    })
}

impl Store {
    pub fn insert_transfer(&self, transfer: &ContextTransfer) -> StoreResult<()> {
        Self::insert_transfer_in(&self.conn.locked(), transfer)
    }

    pub(super) fn insert_transfer_in(
        conn: &rusqlite::Connection,
        transfer: &ContextTransfer,
    ) -> StoreResult<()> {
        conn.execute(
            &format!("INSERT INTO context_transfers ({COLUMNS}) VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10)"),
            params![
                transfer.transfer_id,
                transfer.kind.as_str(),
                transfer.source_thread_id.as_str(),
                transfer.target_thread_id.as_str(),
                transfer.source_run_id.as_ref().map(TurnId::as_str),
                transfer.status.as_str(),
                transfer.error,
                transfer.created_by.as_str(),
                transfer.created_at,
                transfer.updated_at,
            ],
        )?;
        Ok(())
    }

    fn transfers_where(
        &self,
        filter: &str,
        thread: &ThreadId,
    ) -> StoreResult<Vec<ContextTransfer>> {
        let conn = self.conn.locked();
        row::list(
            &conn,
            &format!(
                "SELECT {COLUMNS} FROM context_transfers WHERE {filter} ORDER BY created_at, rowid"
            ),
            [thread.as_str()],
            read_transfer,
        )
    }

    pub fn transfers_touching(&self, thread: &ThreadId) -> StoreResult<Vec<ContextTransfer>> {
        self.transfers_where("source_thread_id = ?1 OR target_thread_id = ?1", thread)
    }

    pub fn pending_transfers_into(&self, thread: &ThreadId) -> StoreResult<Vec<ContextTransfer>> {
        self.transfers_where("target_thread_id = ?1 AND status = 'pending'", thread)
    }

    pub fn set_transfer_status(
        &self,
        transfer_id: &str,
        status: TransferStatus,
        error: Option<&str>,
        at: Timestamp,
    ) -> StoreResult<()> {
        self.conn.locked().execute(
            "UPDATE context_transfers SET status = ?2, error = COALESCE(?3, error), updated_at = ?4
             WHERE transfer_id = ?1",
            params![transfer_id, status.as_str(), error, at],
        )?;
        Ok(())
    }
}
