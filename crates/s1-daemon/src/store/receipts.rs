use rusqlite::{OptionalExtension, params};
use s1_protocol::model::Timestamp;
use serde_json::Value;

use super::{Store, StoreResult};

use crate::sync::LockExt;

impl Store {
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
