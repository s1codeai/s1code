use super::Store;
use crate::remote::{AuthError, Proof};
use crate::sync::LockExt;
use rusqlite::{OptionalExtension, Transaction, params};
use s1_protocol::remote::Device;
use uuid::Uuid;

pub(crate) struct Session {
    pub id: String,
    pub device: String,
    pub expires: i64,
}

fn record(tx: &Transaction<'_>, proof: Option<&Proof>, now: i64) -> Result<(), AuthError> {
    if let Some(proof) = proof {
        tx.execute("DELETE FROM dpop_proofs WHERE expires_at<=?1", [now])?;
        if tx.execute(
            "INSERT INTO dpop_proofs VALUES (?1,?2,?3) ON CONFLICT DO NOTHING",
            params![proof.key, proof.jti, proof.expires],
        )? != 1
        {
            return Err(AuthError::Invalid);
        }
    }
    Ok(())
}

impl Store {
    pub(crate) fn grant(&self, digest: &str, now: i64, expires: i64) -> Result<(), AuthError> {
        let mut conn = self.conn.locked();
        let tx = conn.transaction()?;
        tx.execute("DELETE FROM pairing_links WHERE expires_at<=?1", [now])?;
        tx.execute(
            "INSERT INTO pairing_links VALUES (?1,?2)",
            params![digest, expires],
        )?;
        tx.commit()?;
        Ok(())
    }

    pub(crate) fn exchange(
        &self,
        code: &str,
        label: &str,
        token: &str,
        proof: Option<&Proof>,
        now: i64,
        expires: i64,
    ) -> Result<(), AuthError> {
        let mut conn = self.conn.locked();
        let tx = conn.transaction()?;
        if tx.execute(
            "DELETE FROM pairing_links WHERE digest=?1 AND expires_at>?2",
            params![code, now],
        )? != 1
        {
            return Err(AuthError::Invalid);
        }
        record(&tx, proof, now)?;
        let key = proof.map(|p| &p.key);
        let device = tx
            .query_row(
                "SELECT device_id FROM client_devices WHERE proof_key=?1 AND revoked_at IS NULL",
                [key],
                |r| r.get::<_, String>(0),
            )
            .optional()?;
        let id = match device {
            Some(device) => device,
            None => {
                let id = Uuid::new_v4().to_string();
                tx.execute("INSERT INTO client_devices(device_id, device_name, paired_at,last_seen_at,proof_key) VALUES (?1,?2,?3,?3,?4)",params![id,label,now,key])?;
                id
            }
        };
        tx.execute("DELETE FROM auth_sessions WHERE expires_at<=?1", [now])?;
        tx.execute(
            "INSERT INTO auth_sessions VALUES (?1,?2,?3,?4)",
            params![Uuid::new_v4().to_string(), token, id, expires],
        )?;
        tx.commit()?;
        Ok(())
    }

    pub(crate) fn ticket(
        &self,
        token: &str,
        ticket: &str,
        proof: Option<&Proof>,
        now: i64,
        expires: i64,
    ) -> Result<(), AuthError> {
        let mut conn = self.conn.locked();
        let tx = conn.transaction()?;
        let id = tx
            .query_row(
                "SELECT s.id FROM auth_sessions s JOIN client_devices d ON d.device_id=s.device_id
            WHERE s.digest=?1 AND s.expires_at>?2 AND d.revoked_at IS NULL AND d.proof_key IS ?3",
                params![token, now, proof.map(|p| &p.key)],
                |r| r.get::<_, String>(0),
            )
            .optional()?
            .ok_or(AuthError::Invalid)?;
        record(&tx, proof, now)?;
        tx.execute("DELETE FROM ws_tickets WHERE expires_at<=?1", [now])?;
        tx.execute(
            "INSERT INTO ws_tickets VALUES (?1,?2,'rpc',?3)",
            params![ticket, id, expires],
        )?;
        tx.commit()?;
        Ok(())
    }

    pub(crate) fn admit(
        &self,
        ticket: &str,
        proof: Option<&Proof>,
        now: i64,
    ) -> Result<Session, AuthError> {
        let mut conn = self.conn.locked();
        let tx = conn.transaction()?;
        let session=tx.query_row("SELECT s.id,s.device_id,s.expires_at FROM ws_tickets t JOIN auth_sessions s ON s.id=t.session_id
            JOIN client_devices d ON d.device_id=s.device_id WHERE t.digest=?1 AND t.audience='rpc' AND t.expires_at>?2 AND s.expires_at>?2 AND d.revoked_at IS NULL AND d.proof_key IS ?3",
            params![ticket, now, proof.map(|p| &p.key)],|r|Ok(Session { id:r.get(0)?, device:r.get(1)?, expires:r.get(2)? })).optional()?.ok_or(AuthError::Invalid)?;
        record(&tx, proof, now)?;
        tx.execute(
            "UPDATE client_devices SET last_seen_at=?2 WHERE device_id=?1",
            params![session.device, now],
        )?;
        tx.commit()?;
        Ok(session)
    }

    pub(crate) fn active_session(&self, id: &str, now: i64) -> Result<bool, AuthError> {
        Ok(self.conn.locked().query_row("SELECT EXISTS(SELECT 1 FROM auth_sessions s JOIN client_devices d ON s.device_id=d.device_id WHERE s.id=?1 AND s.expires_at>?2 AND d.revoked_at IS NULL)",params![id,now],|r|r.get(0))?)
    }

    pub(crate) fn devices(&self) -> Result<Vec<Device>, AuthError> {
        let conn = self.conn.locked();
        let mut query=conn.prepare("SELECT device_id,device_name,paired_at,last_seen_at,revoked_at FROM client_devices ORDER BY paired_at,device_id")?;
        Ok(query
            .query_map([], |r| {
                Ok(Device {
                    id: r.get(0)?,
                    label: r.get(1)?,
                    paired_at: r.get(2)?,
                    last_seen_at: r.get(3)?,
                    revoked_at: r.get(4)?,
                })
            })?
            .collect::<Result<Vec<_>, _>>()?)
    }

    pub(crate) fn revoke(&self, id: &str, now: i64) -> Result<bool, AuthError> {
        Ok(self.conn.locked().execute(
            "UPDATE client_devices SET revoked_at=COALESCE(revoked_at,?2) WHERE device_id=?1",
            params![id, now],
        )? == 1)
    }
}
