use super::Store;
use crate::{remote::AuthError, sync::LockExt};
use rusqlite::{Connection, OptionalExtension, Transaction, params};
use s1_protocol::connect::{Approval, ConnectDevice};

#[derive(Clone, Copy, PartialEq, Eq)]
pub(super) enum Standing {
    Pending,
    Approved,
    Denied,
    Removed,
    Asking,
}

impl Standing {
    fn parse(value: &str) -> Option<Self> {
        Some(match value {
            "pending" => Self::Pending,
            "approved" => Self::Approved,
            "denied" => Self::Denied,
            "removed" => Self::Removed,
            "asking" => Self::Asking,
            _unknown => return None,
        })
    }

    fn as_str(self) -> &'static str {
        match self {
            Self::Pending => "pending",
            Self::Approved => "approved",
            Self::Denied => "denied",
            Self::Removed => "removed",
            Self::Asking => "asking",
        }
    }

    fn listed(self) -> Option<Approval> {
        match self {
            Self::Pending | Self::Asking => Some(Approval::Pending),
            Self::Approved => Some(Approval::Approved),
            Self::Denied => Some(Approval::Denied),
            Self::Removed => None,
        }
    }
}

impl Store {
    pub(crate) fn next_connect_expiry(&self, now: i64) -> Result<Option<i64>, AuthError> {
        Ok(self.conn.locked().query_row("SELECT MIN(expires_at) FROM pairing_links p JOIN connect_devices d ON p.connect_key=d.key WHERE d.state IN ('pending','asking') AND expires_at>?1 AND revoked_at IS NULL AND consumed_at IS NULL",[now],|r|r.get(0))?)
    }
    pub(crate) fn connect_waiting(&self, key: &str, now: i64) -> Result<bool, AuthError> {
        let conn = self.conn.locked();
        let held = standing(&conn, key)?;
        waits(&conn, key, held, now)
    }
    pub(crate) fn pending_connect(
        &self,
        key: &str,
        now: i64,
    ) -> Result<Option<(String, i64)>, AuthError> {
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
        let mut q = conn.prepare("SELECT key,label,requested_at,state FROM connect_devices WHERE state IN ('approved','denied') OR EXISTS
            (SELECT 1 FROM pairing_links p WHERE p.connect_key=key AND p.expires_at>?1 AND p.revoked_at IS NULL AND p.consumed_at IS NULL) ORDER BY requested_at DESC,key")?;
        let mut rows = q.query([now])?;
        let mut devices = Vec::new();
        while let Some(r) = rows.next()? {
            let state: String = r.get(3)?;
            let held = Standing::parse(&state).ok_or(AuthError::Unavailable)?;
            let Some(state) = held.listed() else {
                continue;
            };
            devices.push(ConnectDevice {
                key: r.get(0)?,
                label: r.get(1)?,
                requested_at: r.get(2)?,
                state,
            });
        }
        Ok(devices)
    }

    pub(crate) fn decide_connect(
        &self,
        key: &str,
        approve: bool,
        now: i64,
    ) -> Result<(), AuthError> {
        let mut conn = self.conn.locked();
        let tx = conn.transaction()?;
        let changed = if approve {
            tx.execute("UPDATE connect_devices SET state='approved' WHERE key=?1 AND state IN ('pending','asking') AND EXISTS
                (SELECT 1 FROM pairing_links WHERE connect_key=?1 AND expires_at>?2 AND revoked_at IS NULL AND consumed_at IS NULL)",params![key,now])?
        } else {
            withdraw_grants(&tx, Some(key), now)?;
            tx.execute("UPDATE connect_devices SET state='denied' WHERE key=?1 AND state IN ('pending','asking')",[key])?
        };
        if changed == 0 {
            return Err(AuthError::Device);
        }
        tx.commit()?;
        Ok(())
    }

    pub(crate) fn withdraw_connect(&self, now: i64) -> Result<(), AuthError> {
        let mut conn = self.conn.locked();
        let tx = conn.transaction()?;
        withdraw_grants(&tx, None, now)?;
        tx.commit()?;
        Ok(())
    }

    pub(crate) fn connect_account(&self, account: &str, now: i64) -> Result<(), AuthError> {
        let mut conn = self.conn.locked();
        let tx = conn.transaction()?;
        let held: Option<String> =
            tx.query_row("SELECT account FROM connect_policy", [], |r| r.get(0))?;
        if held.as_deref() == Some(account) {
            return Ok(());
        }
        if held.is_some() {
            tx.execute("DELETE FROM connect_devices", [])?;
            tx.execute("UPDATE auth_sessions SET revoked_at=?1 WHERE connect_key IS NOT NULL AND revoked_at IS NULL", [now])?;
        }
        tx.execute("UPDATE connect_policy SET account=?1", [account])?;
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

pub(super) fn withdraw_grants(
    tx: &Transaction<'_>,
    key: Option<&str>,
    now: i64,
) -> Result<(), AuthError> {
    tx.execute("UPDATE pairing_links SET revoked_at=?2 WHERE connect_key IS NOT NULL AND (?1 IS NULL OR connect_key=?1) AND revoked_at IS NULL",params![key,now])?;
    Ok(())
}

fn standing(conn: &Connection, key: &str) -> Result<Option<Standing>, AuthError> {
    conn.query_row(
        "SELECT state FROM connect_devices WHERE key=?1",
        [key],
        |r| r.get::<_, String>(0),
    )
    .optional()?
    .map(|state| Standing::parse(&state).ok_or(AuthError::Unavailable))
    .transpose()
}

fn waits(
    conn: &Connection,
    key: &str,
    held: Option<Standing>,
    now: i64,
) -> Result<bool, AuthError> {
    Ok(match held {
        Some(Standing::Approved) => false,
        Some(Standing::Denied | Standing::Removed | Standing::Asking) => true,
        None | Some(Standing::Pending) => conn.query_row(
            "SELECT required AND NOT EXISTS(SELECT 1 FROM auth_sessions s JOIN client_devices d ON d.device_id=s.device_id
                WHERE d.proof_key=?1 AND d.revoked_at IS NULL AND s.revoked_at IS NULL AND s.expires_at>?2) FROM connect_policy",
            params![key, now],
            |r| r.get(0),
        )?,
    })
}

pub(super) fn stand(
    tx: &Transaction<'_>,
    key: &str,
    label: Option<&str>,
    state: Standing,
    now: i64,
) -> Result<(), AuthError> {
    tx.execute(
        "INSERT INTO connect_devices(key,label,requested_at,state) VALUES (?1,?2,?3,?4) ON CONFLICT(key) DO UPDATE SET
            label=COALESCE(excluded.label,label), requested_at=CASE WHEN state=excluded.state THEN requested_at ELSE excluded.requested_at END, state=excluded.state",
        params![key, label, now, state.as_str()],
    )?;
    Ok(())
}

fn removed(conn: &Connection, machine: &str, key: &str) -> Result<bool, AuthError> {
    let known = "SELECT c.state FROM client_devices d JOIN connect_devices c ON c.key=d.proof_key WHERE d.machine_id=?1";
    let inside = "EXISTS(SELECT 1 FROM client_devices WHERE proof_key=?2 AND revoked_at IS NULL)";
    Ok(conn.query_row(
        &format!("SELECT 'removed' IN ({known}) AND 'approved' NOT IN ({known}) AND NOT {inside}"),
        [machine, key],
        |r| r.get(0),
    )?)
}

pub(super) fn admit(
    tx: &Transaction<'_>,
    key: &str,
    label: Option<&str>,
    machine: Option<&str>,
    ask: bool,
    now: i64,
) -> Result<bool, AuthError> {
    let held = match (standing(tx, key)?, machine) {
        (None, Some(machine)) if removed(tx, machine, key)? => Some(Standing::Removed),
        (held, _machine) => held,
    };
    let next = match held {
        Some(Standing::Denied) if !ask => return Err(AuthError::Denied),
        Some(Standing::Removed) if !ask => return Err(AuthError::Removed),
        Some(Standing::Denied | Standing::Removed | Standing::Asking) => Standing::Asking,
        None | Some(Standing::Pending | Standing::Approved) => {
            if waits(tx, key, held, now)? {
                Standing::Pending
            } else {
                Standing::Approved
            }
        }
    };
    stand(tx, key, label, next, now)?;
    if next != Standing::Approved {
        tx.execute("UPDATE pairing_links SET connect_approval=1 WHERE connect_key=?1 AND consumed_at IS NULL AND revoked_at IS NULL",[key])?;
    }
    Ok(next == Standing::Approved)
}

pub(super) fn refusal(conn: &Connection, key: Option<&str>) -> Result<AuthError, AuthError> {
    let held = key.map(|key| standing(conn, key)).transpose()?.flatten();
    Ok(match held {
        Some(Standing::Removed) => AuthError::Removed,
        None
        | Some(Standing::Pending | Standing::Approved | Standing::Denied | Standing::Asking) => {
            AuthError::Invalid
        }
    })
}

pub(super) fn invited(tx: &Transaction<'_>, key: &str) -> Result<(), AuthError> {
    tx.execute(
        "DELETE FROM connect_devices WHERE key=?1 AND state<>'approved'",
        [key],
    )?;
    Ok(())
}
