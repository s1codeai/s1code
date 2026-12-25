use super::Store;
use crate::remote::{AuthError, Proof};
use crate::sync::LockExt;
use rusqlite::{OptionalExtension, Transaction, params};
use s1_protocol::peer::Access;
use s1_protocol::remote::{
    AccessSnapshot, AuthorizedClient, Device, Grants, PairOptions, PendingLink, Scope,
    SessionRevocation,
};
use uuid::Uuid;

pub(crate) enum GrantSource<'a> {
    Connect(&'a str, &'a str, bool),
    Peer(&'a str),
}

pub(crate) struct Session {
    pub id: String,
    pub device: String,
    pub grants: Grants,
}

pub(crate) enum Requested<'a> {
    Scopes(&'a str),
    Peer(Access),
}

impl Requested<'_> {
    fn within(&self, allowed: &Grants) -> Result<(Grants, Option<Access>), AuthError> {
        let (grants, access) = match self {
            Self::Scopes(text) => (Grants::parse(text).ok_or(AuthError::Scope)?, None),
            Self::Peer(mode) => (mode.grants(), Some(*mode)),
        };
        if grants
            .scopes()
            .iter()
            .any(|scope| !allowed.contains(*scope))
        {
            return Err(AuthError::Scope);
        }
        Ok((grants, access))
    }
}

pub(crate) struct Issue<'a> {
    pub code: &'a str,
    pub label: &'a str,
    pub digest: &'a str,
    pub proof: Option<&'a Proof>,
    pub requested: Option<Requested<'a>>,
    pub now: i64,
    pub expires: i64,
}
fn stored(raw: String, standard: bool) -> Result<Grants, AuthError> {
    let scoped = Grants::parse(&raw).ok_or(AuthError::Unavailable)?;
    Ok(match (standard, scoped.contains(Scope::RelayConfigure)) {
        (true, true) => Grants::owner(),
        (true, false) => Grants::standard(),
        (false, _) => scoped,
    })
}
fn prune_links(tx: &Transaction<'_>, now: i64) -> Result<(), AuthError> {
    tx.execute("DELETE FROM pairing_links WHERE expires_at<=?1 OR (issuer_session IS NOT NULL AND consumed_at IS NULL AND NOT EXISTS (
            SELECT 1 FROM auth_sessions s JOIN client_devices d ON d.device_id=s.device_id
            WHERE s.id=issuer_session AND s.revoked_at IS NULL AND d.revoked_at IS NULL AND s.expires_at>?1))", [now])?;
    Ok(())
}

fn prune(tx: &Transaction<'_>, now: i64) -> Result<(), AuthError> {
    prune_links(tx, now)?;
    tx.execute("DELETE FROM ws_tickets WHERE expires_at<=?1", [now])?;
    tx.execute("DELETE FROM dpop_proofs WHERE expires_at<=?1", [now])?;
    tx.execute(
        "DELETE FROM auth_sessions WHERE expires_at<=?1 OR revoked_at<=?1",
        [now.saturating_sub(30 * 24 * 3600 * 1000)],
    )?;
    tx.execute("DELETE FROM client_devices WHERE NOT EXISTS (SELECT 1 FROM auth_sessions s WHERE s.device_id=client_devices.device_id)", [])?;
    Ok(())
}

fn record(tx: &Transaction<'_>, proof: Option<&Proof>, now: i64) -> Result<(), AuthError> {
    if let Some(proof) = proof {
        tx.execute("DELETE FROM dpop_proofs WHERE expires_at<=?1", [now])?;
        if tx.execute(
            "INSERT INTO dpop_proofs VALUES (?1,?2,?3) ON CONFLICT DO NOTHING",
            params![proof.key, proof.jti, proof.expires],
        )? != 1
        {
            return Err(AuthError::Proof(s1_protocol::remote::ProofReason::Replay));
        }
    }
    Ok(())
}

impl Store {
    pub(crate) fn discard_abandoned_computer_links(&self) -> rusqlite::Result<()> {
        self.conn.locked().execute(
            "DELETE FROM pairing_links WHERE digest LIKE 'computer:%' AND consumed_at IS NULL",
            [],
        )?;
        Ok(())
    }

    pub(crate) fn grant(
        &self,
        digest: &str,
        options: &PairOptions,
        grants: &Grants,
        now: i64,
        expires: i64,
        source: Option<GrantSource<'_>>,
    ) -> Result<String, AuthError> {
        let label = options
            .label
            .as_deref()
            .map(str::trim)
            .filter(|s| !s.is_empty());
        let standard = options.scopes.is_empty()
            && !options.read_only
            && [Grants::standard(), Grants::owner()].contains(grants);
        let (id, connect_key, approval, issuer) = match source {
            None => (Uuid::new_v4().to_string(), None, false, None),
            Some(GrantSource::Connect(id, key, approval)) => {
                (id.to_owned(), Some(key), approval, None)
            }
            Some(GrantSource::Peer(session)) => {
                (Uuid::new_v4().to_string(), None, false, Some(session))
            }
        };
        let mut conn = self.conn.locked();
        let tx = conn.transaction()?;
        prune(&tx, now)?;
        let mut label = label.map(str::to_owned);
        if let Some(session) = issuer {
            let via: String = tx.query_row("SELECT s.client_label FROM auth_sessions s JOIN client_devices d ON d.device_id=s.device_id
                WHERE s.id=?1 AND s.digest LIKE 'peer-session:%' AND s.revoked_at IS NULL
                AND d.revoked_at IS NULL AND s.expires_at>?2", params![session,now], |r| r.get(0))
                .optional()?.ok_or(AuthError::Invalid)?;
            label = Some(format!(
                "{} · via {}",
                label.as_deref().unwrap_or("s1code"),
                via.strip_prefix("s1code · ").unwrap_or(&via)
            ));
        }
        tx.execute("INSERT INTO pairing_links(id,digest,label,created_at,expires_at,scopes,connect_key,connect_approval,standard_access,issuer_session)
            VALUES (?1,?2,?3,?4,?5,?6,?7,?8,?9,?10)", params![id,digest,label,now,expires,grants.encode(),connect_key,approval,standard,issuer])?;
        tx.commit()?;
        Ok(id)
    }

    pub(crate) fn exchange(&self, issue: Issue<'_>) -> Result<Grants, AuthError> {
        self.exchange_session(issue).map(|session| session.grants)
    }

    pub(crate) fn exchange_session(&self, issue: Issue<'_>) -> Result<Session, AuthError> {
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
        prune_links(&tx, now)?;
        let (raw, connect_key, approval, standard): (String, Option<String>, bool, bool) = tx
            .query_row(
                "SELECT scopes,connect_key,connect_approval,standard_access FROM pairing_links WHERE digest=?1 AND expires_at>?2 AND consumed_at IS NULL AND revoked_at IS NULL",
                params![code, now],
                |r| Ok((r.get(0)?,r.get(1)?,r.get(2)?,r.get(3)?)),
            )
            .optional()?
            .ok_or(AuthError::Invalid)?;
        if let Some(key) = &connect_key {
            if proof.map(|p| &p.key) != Some(key) {
                return Err(AuthError::Invalid);
            }
            if approval && !super::connect::trusted(&tx, key)? {
                record(&tx, proof, now)?;
                tx.execute("INSERT INTO connect_devices VALUES (?1,?2,?3,'pending') ON CONFLICT(key) DO UPDATE SET state='pending', label=excluded.label, requested_at=excluded.requested_at",params![key,label,now])?;
                tx.commit()?;
                return Err(AuthError::ApprovalPending);
            }
        }
        tx.execute(
            "UPDATE pairing_links SET consumed_at=?2 WHERE digest=?1",
            params![code, now],
        )?;
        let allowed = stored(raw, standard)?;
        let (grants, peer_access) = match &requested {
            Some(request) => request.within(&allowed)?,
            None => (allowed, None),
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

        let session = Uuid::new_v4().to_string();
        tx.execute(
            "INSERT INTO auth_sessions(id,digest,device_id,expires_at,scopes,issued_at,client_label,last_seen_at,connect_key,standard_access,peer_access)
            VALUES (?1,?2,?3,?4,?5,?6,?7,?6,?8,?9,?10)",
            params![session, token, id, if connect_key.is_some(){expires.min(now+3_600_000)}else{expires},grants.encode(),now,label,connect_key,standard && requested.is_none(),peer_access.map(Access::as_str)],
        )?;
        tx.commit()?;
        Ok(Session {
            id: session,
            device: id,
            grants,
        })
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
        let (raw, standard) = tx.query_row(
            "UPDATE auth_sessions SET expires_at=MAX(expires_at,?4) WHERE digest=?1 AND connect_key IS NULL AND expires_at>?2 AND revoked_at IS NULL AND device_id IN
             (SELECT device_id FROM client_devices WHERE proof_key=?3 AND revoked_at IS NULL) RETURNING scopes,standard_access",
            params![digest,now,proof.key,expires],|row|Ok((row.get(0)?,row.get(1)?))
        ).optional()?.ok_or(AuthError::Invalid)?;
        let grants = stored(raw, standard)?;
        record(&tx, Some(proof), now)?;
        tx.commit()?;
        Ok(grants)
    }

    pub(crate) fn claim_computer(
        &self,
        digest: &str,
        session: &str,
        label: &str,
        now: i64,
    ) -> Result<(), AuthError> {
        let mut conn = self.conn.locked();
        let tx = conn.transaction()?;
        let changed = tx.execute(
            "UPDATE pairing_links SET consumed_at=?2 WHERE digest=?1 AND expires_at>?2
             AND consumed_at IS NULL AND revoked_at IS NULL AND connect_key IS NULL",
            params![digest, now],
        )?;
        if changed != 1 {
            return Err(AuthError::Invalid);
        }
        let updated = tx.execute(
            "UPDATE auth_sessions SET client_label=?2, last_seen_at=?3 WHERE id=?1
             AND expires_at>?3 AND revoked_at IS NULL AND device_id IN
             (SELECT device_id FROM client_devices WHERE revoked_at IS NULL)",
            params![session, label, now],
        )?;
        if updated != 1 {
            return Err(AuthError::Device);
        }
        tx.commit()?;
        Ok(())
    }

    pub(crate) fn approve_peer(
        &self,
        pairing: &str,
        ordinary: &str,
        authorized: &str,
        now: i64,
        deadline: i64,
        grants: &Grants,
    ) -> Result<(), AuthError> {
        let mut conn = self.conn.locked();
        let tx = conn.transaction()?;
        prune_links(&tx, now)?;
        let (id, raw, standard): (String, String, bool) = tx.query_row(
            "SELECT id,scopes,standard_access FROM pairing_links WHERE digest IN (?1,?2)
             AND expires_at>?3 AND consumed_at IS NULL AND revoked_at IS NULL AND connect_key IS NULL",
            params![pairing, ordinary, now],
            |row| Ok((row.get(0)?,row.get(1)?,row.get(2)?)),
        ).optional()?.ok_or(AuthError::Invalid)?;
        let allowed = stored(raw, standard)?;
        if grants
            .scopes()
            .iter()
            .any(|scope| !allowed.contains(*scope))
        {
            return Err(AuthError::Scope);
        }
        tx.execute(
            "UPDATE pairing_links SET digest=?2, expires_at=min(expires_at,?3),scopes=?4,standard_access=0 WHERE id=?1",
            params![id,authorized,deadline,grants.encode()],
        )?;
        tx.commit()?;
        Ok(())
    }

    pub(crate) fn peer_session(&self, digest: &str, now: i64) -> Result<(String, i64), AuthError> {
        let conn = self.conn.locked();
        conn.query_row(
            "UPDATE auth_sessions SET last_seen_at=?2 WHERE digest=?1 AND expires_at>?2
             AND revoked_at IS NULL AND connect_key IS NULL AND device_id IN
             (SELECT device_id FROM client_devices WHERE revoked_at IS NULL AND proof_key IS NULL)
             RETURNING id,expires_at",
            params![digest, now],
            |row| Ok((row.get(0)?, row.get(1)?)),
        )
        .optional()?
        .ok_or(AuthError::Invalid)
    }

    pub(crate) fn renew_peer(&self, id: &str, now: i64, until: i64) -> Result<i64, AuthError> {
        let conn = self.conn.locked();
        conn.query_row(
            "UPDATE auth_sessions SET expires_at=MAX(expires_at,?3),last_seen_at=?2
             WHERE id=?1 AND expires_at>?2 AND revoked_at IS NULL AND digest LIKE 'peer-session:%'
             AND device_id IN (SELECT device_id FROM client_devices WHERE revoked_at IS NULL)
             RETURNING expires_at",
            params![id, now, until],
            |row| row.get(0),
        )
        .optional()?
        .ok_or(AuthError::Invalid)
    }

    pub(crate) fn ticket(
        &self,
        token: &str,
        ticket: &str,
        proof: Option<&Proof>,
        now: i64,
        expires: i64,
        maintenance: bool,
    ) -> Result<(), AuthError> {
        let mut conn = self.conn.locked();
        let tx = conn.transaction()?;
        let id = tx
            .query_row(
                "SELECT s.id FROM auth_sessions s JOIN client_devices d ON d.device_id=s.device_id
            WHERE s.digest=?1 AND s.expires_at>?2 AND s.revoked_at IS NULL AND d.revoked_at IS NULL AND d.proof_key IS ?3",
                params![token, now, proof.map(|p| &p.key)],
                |r| r.get::<_, String>(0),
            )
            .optional()?
            .ok_or(AuthError::Invalid)?;
        record(&tx, proof, now)?;
        tx.execute("DELETE FROM ws_tickets WHERE expires_at<=?1", [now])?;
        tx.execute(
            "INSERT INTO ws_tickets VALUES (?1,?2,?3,?4)",
            params![ticket, id, ticket_audience(maintenance), expires],
        )?;
        tx.commit()?;
        Ok(())
    }

    pub(crate) fn admit(
        &self,
        ticket: &str,
        proof: Option<&Proof>,
        now: i64,
        maintenance: bool,
    ) -> Result<Session, AuthError> {
        let mut conn = self.conn.locked();
        let tx = conn.transaction()?;
        let (id, device, scopes, standard) = tx.query_row(
            "SELECT s.id,s.device_id,s.scopes,s.standard_access FROM ws_tickets t JOIN auth_sessions s ON s.id=t.session_id
             JOIN client_devices d ON d.device_id=s.device_id WHERE t.digest=?1 AND t.audience=?4 AND t.expires_at>?2 AND s.expires_at>?2 AND s.revoked_at IS NULL AND d.revoked_at IS NULL AND d.proof_key IS ?3",
            params![ticket,now,proof.map(|p|&p.key),ticket_audience(maintenance)],|r|Ok((r.get(0)?,r.get(1)?,r.get(2)?,r.get(3)?))
        ).optional()?.ok_or(AuthError::Invalid)?;
        let session = Session {
            id,
            device,
            grants: stored(scopes, standard)?,
        };
        record(&tx, proof, now)?;
        tx.execute(
            "UPDATE client_devices SET last_seen_at=?2 WHERE device_id=?1",
            params![session.device, now],
        )?;
        tx.execute(
            "UPDATE auth_sessions SET last_seen_at=?2 WHERE id=?1",
            params![session.id, now],
        )?;
        tx.commit()?;
        Ok(session)
    }

    pub(crate) fn live_until(
        &self,
        id: &str,
        held: &Grants,
        now: i64,
    ) -> Result<Option<(String, i64)>, AuthError> {
        let conn = self.conn.locked();
        let Some((expires, device)) = conn
            .query_row(
                "SELECT s.expires_at,s.device_id FROM auth_sessions s JOIN client_devices d ON s.device_id=d.device_id
                 WHERE s.id=?1 AND s.revoked_at IS NULL AND d.revoked_at IS NULL",
                [id],
                |r| Ok((r.get::<_, i64>(0)?, r.get::<_, String>(1)?)),
            )
            .optional()?
        else {
            return Ok(None);
        };
        if expires > now {
            return Ok(Some((id.to_owned(), expires)));
        }
        let mut renewals = conn.prepare(
            "SELECT s.id,s.expires_at,s.scopes,s.standard_access FROM auth_sessions s JOIN client_devices d ON s.device_id=d.device_id
             WHERE s.device_id=?1 AND d.proof_key IS NOT NULL AND s.expires_at>?2 AND s.revoked_at IS NULL
             ORDER BY s.expires_at DESC,s.id",
        )?;
        let rows = renewals.query_map(params![device, now], |r| {
            Ok((
                r.get::<_, String>(0)?,
                r.get::<_, i64>(1)?,
                r.get::<_, String>(2)?,
                r.get::<_, bool>(3)?,
            ))
        })?;
        for row in rows {
            let (successor, expires, scopes, standard) = row?;
            let granted = stored(scopes, standard)?;
            if held.scopes().iter().all(|scope| granted.contains(*scope)) {
                return Ok(Some((successor, expires)));
            }
        }
        Ok(None)
    }

    pub(crate) fn has_device_access(&self, now: i64) -> Result<bool, AuthError> {
        Ok(self.conn.locked().query_row(
            "SELECT EXISTS(SELECT 1 FROM pairing_links
                WHERE consumed_at IS NULL AND revoked_at IS NULL AND expires_at>?1)
             OR EXISTS(SELECT 1 FROM auth_sessions s JOIN client_devices d ON d.device_id=s.device_id
                WHERE s.expires_at>?1 AND s.revoked_at IS NULL AND d.revoked_at IS NULL)",
            [now],
            |row| row.get(0),
        )?)
    }

    pub(crate) fn access_snapshot(
        &self,
        current: Option<&str>,
        grants: &Grants,
        now: i64,
    ) -> Result<AccessSnapshot, AuthError> {
        let mut conn = self.conn.locked();
        let tx = conn.transaction()?;
        prune(&tx, now)?;
        let mut links = Vec::new();
        {
            let mut q = tx.prepare("SELECT id,label,created_at,expires_at,scopes,standard_access FROM pairing_links WHERE consumed_at IS NULL AND revoked_at IS NULL AND expires_at>?1 ORDER BY created_at DESC,id")?;
            let mut rows = q.query([now])?;
            while let Some(r) = rows.next()? {
                links.push(PendingLink {
                    id: r.get(0)?,
                    label: r.get(1)?,
                    created_at: r.get(2)?,
                    expires_at: r.get(3)?,
                    scopes: stored(r.get(4)?, r.get(5)?)?.scopes().to_vec(),
                });
            }
        }
        let mut clients = Vec::new();
        {
            let mut q = tx.prepare("SELECT s.id,s.client_label,s.issued_at,s.last_seen_at,COALESCE(s.revoked_at,d.revoked_at),s.scopes,s.standard_access,
                s.digest LIKE 'peer-session:%',s.expires_at,s.peer_access,
                CASE WHEN s.device_id=(SELECT device_id FROM auth_sessions WHERE id=?2) THEN 1
                ELSE COUNT(*) FILTER (WHERE s.revoked_at IS NULL AND d.revoked_at IS NULL) OVER (PARTITION BY s.device_id) END
                FROM auth_sessions s JOIN client_devices d ON d.device_id=s.device_id
                WHERE s.expires_at>?1 ORDER BY s.issued_at DESC,s.id")?;
            let mut rows = q.query(params![now, current])?;
            while let Some(r) = rows.next()? {
                let id: String = r.get(0)?;
                let agent_link = r.get::<_, bool>(7)?;
                let granted = stored(r.get(5)?, r.get(6)?)?;
                let peer_access = r
                    .get::<_, Option<String>>(9)?
                    .map(|mode| {
                        Access::parse(&mode)
                            .filter(|access| agent_link && access.grants() == granted)
                            .ok_or(AuthError::Unavailable)
                    })
                    .transpose()?;
                clients.push(AuthorizedClient {
                    connected: false,
                    agent_link,
                    revocable_sessions: Some(r.get(10)?),
                    peer_access,
                    expires_at: Some(r.get(8)?),
                    current: Some(id.as_str()) == current,
                    id,
                    name: r.get(1)?,
                    paired_at: r.get(2)?,
                    last_seen_at: r.get(3)?,
                    revoked_at: r.get(4)?,
                    scopes: granted.scopes().to_vec(),
                });
            }
        }
        tx.commit()?;
        Ok(AccessSnapshot {
            tailnet_access: None,
            network_access: Default::default(),
            endpoints: vec![],
            can_configure_serve: false,
            links,
            clients,
            scopes: grants.scopes().to_vec(),
        })
    }

    pub(crate) fn revoke_link(&self, id: &str, now: i64) -> Result<(), AuthError> {
        let changed = self.conn.locked().execute("UPDATE pairing_links SET revoked_at=?2 WHERE id=?1 AND consumed_at IS NULL AND revoked_at IS NULL AND expires_at>?2",params![id,now])?;
        if changed == 0 {
            return Err(AuthError::Device);
        }
        Ok(())
    }

    pub(crate) fn revoke_sessions(
        &self,
        current: Option<&str>,
        target: Option<&SessionRevocation>,
        now: i64,
    ) -> Result<(), AuthError> {
        let mut conn = self.conn.locked();
        let tx = conn.transaction()?;
        if let Some(target) = target {
            let (id, whole_device) = match target {
                SessionRevocation::Session { session_id } => (session_id, false),
                SessionRevocation::Device { id } => (id, true),
            };
            if current == Some(id.as_str()) {
                return Err(AuthError::Scope);
            }
            let device: String = tx
                .query_row(
                    "UPDATE auth_sessions SET revoked_at=?2 WHERE id=?1 AND revoked_at IS NULL AND expires_at>?2 RETURNING device_id",
                    params![id, now],
                    |r| r.get(0),
                )
                .optional()?
                .ok_or(AuthError::Device)?;
            tx.execute(
                "UPDATE client_devices SET revoked_at=?2 WHERE device_id=?1 AND revoked_at IS NULL
                    AND device_id IS NOT (SELECT device_id FROM auth_sessions WHERE id=?3)
                    AND (?4 OR NOT EXISTS (SELECT 1 FROM auth_sessions WHERE device_id=?1 AND revoked_at IS NULL AND expires_at>?2))",
                params![device,now,current,whole_device],
            )?;
        } else {
            tx.execute(
                "UPDATE auth_sessions SET revoked_at=COALESCE(revoked_at,?2) WHERE id IS NOT ?1",
                params![current, now],
            )?;
            tx.execute("UPDATE pairing_links SET revoked_at=?1 WHERE consumed_at IS NULL AND revoked_at IS NULL",[now])?;
        }
        tx.commit()?;
        Ok(())
    }

    pub(crate) fn leave(&self, session: &str, now: i64) -> Result<(), AuthError> {
        let mut conn = self.conn.locked();
        let tx = conn.transaction()?;
        for table in ["client_devices", "auth_sessions"] {
            tx.execute(
                &format!(
                    "UPDATE {table} SET revoked_at=?2 WHERE revoked_at IS NULL
                     AND device_id=(SELECT device_id FROM auth_sessions WHERE id=?1)"
                ),
                params![session, now],
            )?;
        }
        tx.commit()?;
        Ok(())
    }

    pub(crate) fn devices(&self, now: i64) -> Result<Vec<Device>, AuthError> {
        let mut conn = self.conn.locked();
        let tx = conn.transaction()?;
        prune(&tx, now)?;
        let devices = {
            let mut query=tx.prepare("SELECT d.device_id,d.device_name,d.paired_at,d.last_seen_at,d.revoked_at,EXISTS(SELECT 1 FROM auth_sessions s WHERE s.device_id=d.device_id AND s.revoked_at IS NULL AND s.expires_at>?1 AND d.revoked_at IS NULL) FROM client_devices d ORDER BY d.paired_at,d.device_id")?;
            query
                .query_map([now], |r| {
                    Ok(Device {
                        id: r.get(0)?,
                        label: r.get(1)?,
                        paired_at: r.get(2)?,
                        last_seen_at: r.get(3)?,
                        revoked_at: r.get(4)?,
                        active: Some(r.get(5)?),
                    })
                })?
                .collect::<Result<Vec<_>, _>>()?
        };
        tx.commit()?;
        Ok(devices)
    }

    pub(crate) fn revoke(&self, id: &str, now: i64) -> Result<bool, AuthError> {
        Ok(self.conn.locked().execute(
            "UPDATE client_devices SET revoked_at=COALESCE(revoked_at,?2) WHERE device_id=?1",
            params![id, now],
        )? == 1)
    }
}

fn ticket_audience(maintenance: bool) -> &'static str {
    if maintenance {
        "rpc-maintenance"
    } else {
        "rpc"
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_unrestricted_standard_links_pass_the_preset_to_the_session() {
        let store = Store::open_in_memory().unwrap();
        let standard = Grants::standard();
        let manual = PairOptions {
            scopes: standard.scopes().to_vec(),
            ..PairOptions::default()
        };
        let defaults = PairOptions::default();
        let limited = Grants::read_only();
        for (name, options, allowed, requested, follows) in [
            ("default", &defaults, &standard, None, true),
            ("explicit", &manual, &standard, None, false),
            ("delegated", &defaults, &limited, None, false),
            (
                "narrowed",
                &defaults,
                &standard,
                Some("orchestration:read"),
                false,
            ),
        ] {
            store.grant(name, options, allowed, 1, 100, None).unwrap();
            let issued = store
                .exchange(Issue {
                    code: name,
                    label: name,
                    digest: name,
                    proof: None,
                    requested: requested.map(Requested::Scopes),
                    now: 2,
                    expires: 100,
                })
                .unwrap();
            assert_eq!(
                issued.encode(),
                requested.map_or_else(|| allowed.encode(), str::to_owned)
            );
            let inherited: bool = store
                .conn
                .locked()
                .query_row(
                    "SELECT standard_access FROM auth_sessions WHERE digest=?1",
                    [name],
                    |row| row.get(0),
                )
                .unwrap();
            assert_eq!(inherited, follows, "{name}");
        }
    }

    #[test]
    fn access_identifies_agent_sessions_without_trusting_the_display_name() {
        let store = Store::open_in_memory().unwrap();
        let grants = Grants::standard();
        for (code, digest) in [("machine", "device"), ("agent", "peer-session:test")] {
            store
                .grant(code, &PairOptions::default(), &grants, 1, 500, None)
                .unwrap();
            store
                .exchange(Issue {
                    code,
                    label: "s1code · Studio",
                    digest,
                    proof: None,
                    requested: None,
                    now: if code == "machine" { 10 } else { 20 },
                    expires: 200,
                })
                .unwrap();
        }
        let snapshot = store.access_snapshot(None, &grants, 30).unwrap();
        let view = serde_json::to_value(&snapshot).unwrap();
        assert_eq!(view["clients"][0]["agent_link"], true);
        assert_eq!(view["clients"][1]["agent_link"], false);
        assert!(
            snapshot
                .clients
                .iter()
                .all(|client| client.peer_access.is_none())
        );
        assert_eq!(view["clients"][0]["expires_at"], 200);
        assert!(!view.to_string().contains("peer-session:test"));
        for value in ["unknown", "full-access"] {
            store
                .conn
                .locked()
                .execute(
                    "UPDATE auth_sessions SET peer_access=?1 WHERE digest='peer-session:test'",
                    [value],
                )
                .unwrap();
            assert!(matches!(
                store.access_snapshot(None, &grants, 30),
                Err(AuthError::Unavailable)
            ));
        }
        assert!(
            store
                .access_snapshot(None, &grants, 200)
                .unwrap()
                .clients
                .is_empty()
        );
    }

    #[test]
    fn sessions_on_one_proof_key_keep_their_own_names_and_activity() {
        let store = Store::open_in_memory().unwrap();
        let grants = Grants::standard();
        for (label, now) in [("Desktop", 10), ("Alternate", 20)] {
            store
                .grant(label, &PairOptions::default(), &grants, now, 3000, None)
                .unwrap();
            let proof = Proof {
                key: "shared".into(),
                jti: label.into(),
                expires: 3000,
            };
            store
                .exchange(Issue {
                    code: label,
                    label,
                    digest: label,
                    proof: Some(&proof),
                    requested: None,
                    now,
                    expires: 3000,
                })
                .unwrap();
        }
        let snapshot = store.access_snapshot(None, &grants, 30).unwrap();
        assert_eq!(snapshot.clients.len(), 2);
        assert_eq!(snapshot.clients[0].name, "Alternate");
        assert_eq!(snapshot.clients[0].last_seen_at, 20);
        assert_eq!(snapshot.clients[1].name, "Desktop");
        assert_eq!(snapshot.clients[1].last_seen_at, 10);
        let current = &snapshot.clients[0].id;
        let other = &snapshot.clients[1].id;
        assert_eq!(snapshot.clients[0].revocable_sessions, Some(2));
        let same_device = store.access_snapshot(Some(current), &grants, 31).unwrap();
        assert_eq!(same_device.clients[1].revocable_sessions, Some(1));
        let single = SessionRevocation::Session {
            session_id: other.clone(),
        };
        assert!(matches!(
            store.revoke_sessions(Some(other), Some(&single), 32),
            Err(AuthError::Scope)
        ));
        store.revoke_sessions(None, Some(&single), 35).unwrap();
        assert_eq!(store.live_until(other, &grants, 36).unwrap(), None);
        assert_eq!(
            store.live_until(current, &grants, 36).unwrap(),
            Some((current.clone(), 3000))
        );
        let stale = SessionRevocation::Device { id: other.clone() };
        assert!(matches!(
            store.revoke_sessions(None, Some(&stale), 37),
            Err(AuthError::Device)
        ));
        assert!(store.live_until(current, &grants, 38).unwrap().is_some());
        let device = SessionRevocation::Device {
            id: current.clone(),
        };
        store.revoke_sessions(None, Some(&device), 39).unwrap();
        assert_eq!(store.live_until(current, &grants, 40).unwrap(), None);
    }
    #[test]
    fn a_socket_outlives_its_session_only_through_a_renewal_on_the_same_key() {
        let store = Store::open_in_memory().unwrap();
        let full = Grants::standard();
        let narrow = Grants::read_only();
        let pair = |code: &str, key: &str, grants: &Grants, now: i64| {
            store
                .grant(
                    code,
                    &PairOptions::default(),
                    grants,
                    now,
                    now + 300_000,
                    Some(GrantSource::Connect(code, key, false)),
                )
                .unwrap();
            let proof = Proof {
                key: key.into(),
                jti: code.into(),
                expires: now + 300_000,
            };
            store
                .exchange(Issue {
                    code,
                    label: "Laptop",
                    digest: code,
                    proof: Some(&proof),
                    requested: None,
                    now,
                    expires: now + 2_592_000_000,
                })
                .unwrap();
            let step = |name: &str| Proof {
                key: key.into(),
                jti: format!("{code}-{name}"),
                expires: now + 300_000,
            };
            store
                .ticket(code, code, Some(&step("ticket")), now, now + 300_000, false)
                .unwrap();
            store
                .admit(code, Some(&step("socket")), now, false)
                .unwrap()
                .id
        };
        let hour = 3_600_000;
        let first = pair("first", "laptop", &full, 0);
        assert_eq!(
            store.live_until(&first, &full, hour - 1).unwrap(),
            Some((first.clone(), hour))
        );
        assert_eq!(store.live_until(&first, &full, hour).unwrap(), None);

        pair("stranger", "other-device", &full, hour - 60_000);
        pair("narrow", "laptop", &narrow, hour - 60_000);
        assert_eq!(store.live_until(&first, &full, hour).unwrap(), None);

        let renewed = pair("renewed", "laptop", &full, hour - 30_000);
        assert_eq!(
            store.live_until(&first, &full, hour).unwrap(),
            Some((renewed.clone(), 2 * hour - 30_000))
        );
        store
            .revoke_sessions(
                None,
                Some(&SessionRevocation::Device {
                    id: renewed.clone(),
                }),
                hour,
            )
            .unwrap();
        assert_eq!(store.live_until(&renewed, &full, hour + 1).unwrap(), None);
        assert!(store.has_device_access(hour + 1).unwrap());
        store.revoke_sessions(None, None, hour).unwrap();
        assert!(!store.has_device_access(hour + 1).unwrap());
    }
    #[test]
    fn expired_grants_and_expired_sessions_cannot_admit_a_socket() {
        let store = Store::open_in_memory().unwrap();
        let grant = Grants::standard();
        store
            .grant("once", &PairOptions::default(), &grant, 0, 300_000, None)
            .unwrap();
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
        store
            .grant(
                "once",
                &PairOptions::default(),
                &grant,
                300_000,
                600_000,
                None,
            )
            .unwrap();
        assert_eq!(store.exchange(issue(300_001)).unwrap(), grant);
        assert!(matches!(
            store.exchange(issue(300_002)),
            Err(AuthError::Invalid)
        ));
        store
            .ticket(
                "access",
                "ticket",
                None,
                2_591_999_999,
                2_592_300_000,
                false,
            )
            .unwrap();
        assert!(matches!(
            store.admit("ticket", None, 2_592_000_000, false),
            Err(AuthError::Invalid)
        ));
    }
}
