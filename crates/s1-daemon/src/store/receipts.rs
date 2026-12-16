use rusqlite::{OptionalExtension, params};
use s1_protocol::model::Timestamp;
use serde_json::Value;

use super::{Store, StoreResult};

use crate::sync::LockExt;

impl Store {
    pub(crate) fn command_owner(&self, session: &str, now: i64) -> StoreResult<Option<String>> {
        Ok(self.conn.locked().query_row(
            "SELECT s.device_id FROM auth_sessions s JOIN client_devices d ON d.device_id=s.device_id
             WHERE s.id=?1 AND s.expires_at>?2 AND s.revoked_at IS NULL AND d.revoked_at IS NULL",
            params![session,now],|r|r.get(0)).optional()?)
    }

    pub(crate) fn launched(
        &self,
        receipt: super::Launch<'_>,
    ) -> StoreResult<Option<s1_protocol::model::ThreadSummary>> {
        let row: Option<(Vec<u8>, String)> = self
            .conn
            .locked()
            .query_row(
                "SELECT digest,thread_id FROM launches WHERE command_id=?1",
                [receipt.command.as_str()],
                |r| Ok((r.get(0)?, r.get(1)?)),
            )
            .optional()?;
        let Some((digest, id)) = row else {
            return Ok(None);
        };
        if digest != receipt.digest {
            return Err(super::StoreError::AlreadyExists);
        }
        self.thread(&s1_protocol::ThreadId::from_raw(id)).map(Some)
    }

    pub fn receipt(&self, command_id: &str) -> StoreResult<Option<Value>> {
        let json: Option<String> = self
            .conn
            .locked()
            .query_row(
                "SELECT result_json FROM mcp_receipts WHERE command_id = ?1",
                [command_id],
                |r| r.get(0),
            )
            .optional()?;
        Ok(json.map(|json| serde_json::from_str(&json)).transpose()?)
    }

    pub fn save_receipt(&self, command_id: &str, result: &Value, at: Timestamp) -> StoreResult<()> {
        self.conn.locked().execute(
            "INSERT OR IGNORE INTO mcp_receipts (command_id, result_json, created_at)
             VALUES (?1, ?2, ?3)",
            params![command_id, result.to_string(), at],
        )?;
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    use super::*;

    #[test]
    fn first_receipt_wins() {
        let store = Store::open_in_memory().unwrap();
        assert_eq!(store.receipt("c").unwrap(), None);
        store.save_receipt("c", &json!({ "n": 1 }), 1).unwrap();
        store.save_receipt("c", &json!({ "n": 2 }), 2).unwrap();
        assert_eq!(store.receipt("c").unwrap(), Some(json!({ "n": 1 })));
    }
}
