use super::Store;
use crate::remote::{AuthError, Proof};
use crate::sync::LockExt;
use rusqlite::{OptionalExtension, Transaction, params};
use s1_protocol::remote::{Device, Grants};
use uuid::Uuid;

pub(crate) struct Session {
    pub id: String,
    pub device: String,
    pub grants: Grants,
}

pub(crate) struct Issue<'a> {
    pub code: &'a str,
    pub label: &'a str,
    pub digest: &'a str,
    pub proof: Option<&'a Proof>,
    pub requested: Option<&'a str>,
    pub now: i64,
    pub expires: i64,
}
fn stored(raw: Option<String>) -> Result<Grants, AuthError> {
    match raw {
        None => Ok(Grants::standard()),
        Some(raw) => Grants::parse(&raw).ok_or(AuthError::Unavailable),
    }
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
    pub(crate) fn grant(
        &self,
        digest: &str,
        grants: &Grants,
        now: i64,
        expires: i64,
    ) -> Result<(), AuthError> {
        let mut conn = self.conn.locked();
        let tx = conn.transaction()?;
        tx.execute("DELETE FROM pairing_links WHERE expires_at<=?1", [now])?;
        tx.execute(
            "INSERT INTO pairing_links(digest,expires_at,scopes) VALUES (?1,?2,?3)",
            params![digest, expires, grants.encode()],
        )?;
        tx.commit()?;
        Ok(())
    }

    pub(crate) fn exchange(&self, issue: Issue<'_>) -> Result<Grants, AuthError> {
        let Issue {
            code,
            label,
            digest: token,
            proof,
            requested,
            now,
            expires,
        } = issue;
        let mut conn = self.conn.locked();
        let tx = conn.transaction()?;
        let raw = tx
            .query_row(
                "DELETE FROM pairing_links WHERE digest=?1 AND expires_at>?2 RETURNING scopes",
                params![code, now],
                |r| r.get::<_, Option<String>>(0),
            )
            .optional()?
            .ok_or(AuthError::Invalid)?;
        let allowed = stored(raw)?;
        let grants = match requested {
            Some(text) => Grants::parse(text)
                .and_then(|requested| allowed.intersect(&requested))
                .ok_or(AuthError::Scope)?,
            None => allowed,
        };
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
            "INSERT INTO auth_sessions(id,digest,device_id,expires_at,scopes) VALUES (?1,?2,?3,?4,?5)",
            params![Uuid::new_v4().to_string(), token, id, expires,grants.encode()],
        )?;
        tx.commit()?;
        Ok(grants)
    }

    pub(crate) fn renew(
        &self,
        digest: &str,
        proof: &Proof,
        now: i64,
        expires: i64,
    ) -> Result<Grants, AuthError> {
        let mut conn = self.conn.locked();
        let tx = conn.transaction()?;
        let raw=tx.query_row(
            "UPDATE auth_sessions SET expires_at=MAX(expires_at,?4) WHERE digest=?1 AND expires_at>?2 AND device_id IN
             (SELECT device_id FROM client_devices WHERE proof_key=?3 AND revoked_at IS NULL) RETURNING scopes",
            params![digest,now,proof.key,expires],|row|row.get::<_,Option<String>>(0)
        ).optional()?.ok_or(AuthError::Invalid)?;
        let grants = stored(raw)?;
        record(&tx, Some(proof), now)?;
        tx.commit()?;
        Ok(grants)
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
        let (id, device, scopes) = tx.query_row(
            "SELECT s.id,s.device_id,s.scopes FROM ws_tickets t JOIN auth_sessions s ON s.id=t.session_id
             JOIN client_devices d ON d.device_id=s.device_id WHERE t.digest=?1 AND t.audience='rpc' AND t.expires_at>?2 AND s.expires_at>?2 AND d.revoked_at IS NULL AND d.proof_key IS ?3",
            params![ticket,now,proof.map(|p|&p.key)],|r|Ok((r.get(0)?,r.get(1)?,r.get(2)?))
        ).optional()?.ok_or(AuthError::Invalid)?;
        let session = Session {
            id,
            device,
            grants: stored(scopes)?,
        };
        record(&tx, proof, now)?;
        tx.execute(
            "UPDATE client_devices SET last_seen_at=?2 WHERE device_id=?1",
            params![session.device, now],
        )?;
        tx.commit()?;
        Ok(session)
    }

    pub(crate) fn live_until(&self, id: &str, now: i64) -> Result<Option<i64>, AuthError> {
        Ok(self.conn.locked().query_row("SELECT s.expires_at FROM auth_sessions s JOIN client_devices d ON s.device_id=d.device_id WHERE s.id=?1 AND s.expires_at>?2 AND d.revoked_at IS NULL",params![id,now],|r|r.get(0)).optional()?)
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

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn expired_grants_and_expired_sessions_cannot_admit_a_socket() {
        let store = Store::open_in_memory().unwrap();
        let grant = Grants::standard();
        store.grant("once", &grant, 0, 300_000).unwrap();
        let issue = |now| Issue {
            code: "once",
            label: "Test",
            digest: "access",
            proof: None,
            requested: None,
            now,
            expires: 2_592_000_000,
        };
        assert!(matches!(
            store.exchange(issue(300_000)),
            Err(AuthError::Invalid)
        ));
        store.grant("once", &grant, 300_000, 600_000).unwrap();
        assert_eq!(store.exchange(issue(300_001)).unwrap(), grant);
        assert!(matches!(
            store.exchange(issue(300_002)),
            Err(AuthError::Invalid)
        ));
        store
            .ticket("access", "ticket", None, 2_591_999_999, 2_592_300_000)
            .unwrap();
        assert!(matches!(
            store.admit("ticket", None, 2_592_000_000),
            Err(AuthError::Invalid)
        ));
    }
}
