use super::Store;
use crate::{remote::AuthError, sync::LockExt};
use rusqlite::{Transaction, params};
use s1_protocol::connect::{Approval, ConnectDevice};

impl Store {
    pub(crate) fn next_connect_expiry(&self, now: i64) -> Result<Option<i64>, AuthError> {
        Ok(self.conn.locked().query_row("SELECT MIN(expires_at) FROM pairing_links p JOIN connect_devices d ON p.connect_key=d.key WHERE d.state='pending' AND expires_at>?1 AND revoked_at IS NULL AND consumed_at IS NULL",[now],|r|r.get(0))?)
    }
    pub(crate) fn connect_waiting(&self, key: &str) -> Result<bool, AuthError> {
        let conn = self.conn.locked();
        let required: bool =
            conn.query_row("SELECT required FROM connect_policy", [], |r| r.get(0))?;
        Ok(required && !trusted(&conn, key)?)
    }
    pub(crate) fn pending_connect(
        &self,
        key: &str,
        now: i64,
    ) -> Result<Option<(String, i64)>, AuthError> {
        use rusqlite::OptionalExtension;
        Ok(self.conn.locked().query_row("SELECT id,expires_at FROM pairing_links WHERE connect_key=?1 AND connect_approval=1 AND expires_at>?2 AND revoked_at IS NULL AND consumed_at IS NULL ORDER BY created_at DESC LIMIT 1",params![key,now],|r|Ok((r.get(0)?,r.get(1)?))).optional()?)
    }
    pub(crate) fn connect_required(&self) -> Result<bool, AuthError> {
        Ok(self
            .conn
            .locked()
            .query_row("SELECT required FROM connect_policy", [], |r| r.get(0))?)
    }

    pub(crate) fn connect_policy(&self, required: bool) -> Result<(), AuthError> {
        self.conn
            .locked()
            .execute("UPDATE connect_policy SET required=?1", [required])?;
        Ok(())
    }

    pub(crate) fn connect_devices(&self, now: i64) -> Result<Vec<ConnectDevice>, AuthError> {
        let conn = self.conn.locked();
        let mut q = conn.prepare("SELECT key,label,requested_at,state FROM connect_devices WHERE state!='pending' OR EXISTS
            (SELECT 1 FROM pairing_links p WHERE p.connect_key=key AND p.expires_at>?1 AND p.revoked_at IS NULL AND p.consumed_at IS NULL) ORDER BY requested_at DESC,key")?;
        let mut rows = q.query([now])?;
        let mut devices = Vec::new();
        while let Some(r) = rows.next()? {
            let state: String = r.get(3)?;
            devices.push(ConnectDevice {
                key: r.get(0)?,
                label: r.get(1)?,
                requested_at: r.get(2)?,
                state: match state.as_str() {
                    "approved" => Approval::Approved,
                    "denied" => Approval::Denied,
                    "pending" => Approval::Pending,
                    _unknown => return Err(AuthError::Unavailable),
                },
            });
        }
        Ok(devices)
    }

    pub(crate) fn decide_connect(
        &self,
        key: &str,
        decision: Option<Approval>,
        now: i64,
    ) -> Result<(), AuthError> {
        let mut conn = self.conn.locked();
        let tx = conn.transaction()?;
        let changed = match decision {
            Some(Approval::Approved) => tx.execute("UPDATE connect_devices SET state='approved' WHERE key=?1 AND state='pending' AND EXISTS
                (SELECT 1 FROM pairing_links WHERE connect_key=?1 AND expires_at>?2 AND revoked_at IS NULL AND consumed_at IS NULL)",params![key,now])?,
            Some(Approval::Denied) => tx.execute("UPDATE connect_devices SET state='denied' WHERE key=?1 AND state='pending'",[key])?,
            None => tx.execute("DELETE FROM connect_devices WHERE key=?1",[key])?,
            Some(Approval::Pending) => return Err(AuthError::Request),
        };
        if changed == 0 {
            return Err(AuthError::Device);
        }
        if decision != Some(Approval::Approved) {
            withdraw_grants(&tx, Some(key), now)?;
        }
        if decision.is_none() {
            tx.execute(
                "UPDATE auth_sessions SET revoked_at=?2 WHERE revoked_at IS NULL AND device_id IN
                (SELECT device_id FROM client_devices WHERE proof_key=?1)",
                params![key, now],
            )?;
        }
        tx.commit()?;
        Ok(())
    }

    pub(crate) fn withdraw_connect(&self, now: i64) -> Result<(), AuthError> {
        let mut conn = self.conn.locked();
        let tx = conn.transaction()?;
        withdraw_grants(&tx, None, now)?;
        tx.execute("UPDATE auth_sessions SET revoked_at=?1 WHERE connect_key IS NOT NULL AND revoked_at IS NULL",[now])?;
        tx.execute("DELETE FROM connect_devices", [])?;
        tx.commit()?;
        Ok(())
    }

    pub(crate) fn connect_replay(
        &self,
        jti: &str,
        nonce: &str,
        until: i64,
        now: i64,
    ) -> Result<(), AuthError> {
        let mut conn = self.conn.locked();
        let tx = conn.transaction()?;
        tx.execute("DELETE FROM connect_replays WHERE expires_at<=?1", [now])?;
        for (namespace, id) in [("jti", jti), ("nonce", nonce)] {
            if tx.execute(
                "INSERT OR IGNORE INTO connect_replays VALUES (?1,?2)",
                params![format!("{namespace}:{id}"), until],
            )? != 1
            {
                return Err(AuthError::Invalid);
            }
        }
        tx.commit()?;
        Ok(())
    }
}

fn withdraw_grants(tx: &Transaction<'_>, key: Option<&str>, now: i64) -> Result<(), AuthError> {
    tx.execute("UPDATE pairing_links SET revoked_at=?2 WHERE connect_key IS NOT NULL AND (?1 IS NULL OR connect_key=?1) AND revoked_at IS NULL",params![key,now])?;
    Ok(())
}

pub(super) fn trusted(conn: &rusqlite::Connection, key: &str) -> Result<bool, AuthError> {
    Ok(conn.query_row(
        "SELECT EXISTS(SELECT 1 FROM connect_devices WHERE key=?1 AND state='approved')",
        [key],
        |r| r.get(0),
    )?)
}
