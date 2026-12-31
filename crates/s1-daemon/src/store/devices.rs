use std::collections::HashMap;

use rusqlite::{Connection, OptionalExtension, Transaction, params};
use s1_protocol::remote::{AccessDevice, AgentPolicy, Grants, Scope};
use uuid::Uuid;

use super::Store;
use super::connect::{Standing, stand, withdraw_grants};
use super::remote::stored;
use crate::remote::{AuthError, Proof};
use crate::sync::LockExt;

const UNNAMED: [&str; 2] = ["S1 Connect", "Client"];

pub(super) struct Keyed {
    pub id: String,
    pub scopes: Option<String>,
}

pub(crate) struct Sharing {
    pub enabled: bool,
    pub agents: AgentPolicy,
}

pub(super) fn named(label: &str) -> Option<&str> {
    let label = label.trim();
    (!label.is_empty() && !UNNAMED.contains(&label)).then_some(label)
}

pub(super) fn keyed(
    tx: &Transaction<'_>,
    proof: Option<&Proof>,
    name: Option<&str>,
    machine: Option<&str>,
    replaces: bool,
    now: i64,
) -> Result<Keyed, AuthError> {
    let key = proof.map(|proof| &proof.key);
    let held = tx
        .query_row(
            "UPDATE client_devices SET device_name=COALESCE(?2,device_name),machine_id=COALESCE(?3,machine_id),last_seen_at=?4
             WHERE proof_key=?1 AND revoked_at IS NULL RETURNING device_id,scopes",
            params![key, name, machine, now],
            |r| {
                Ok(Keyed {
                    id: r.get(0)?,
                    scopes: r.get(1)?,
                })
            },
        )
        .optional()?;
    if let Some(device) = held {
        return Ok(device);
    }
    if let (true, Some(_), Some(machine)) = (replaces, key, machine) {
        retire(tx, machine, now)?;
    }
    let id = Uuid::new_v4().to_string();
    tx.execute(
        "INSERT INTO client_devices(device_id,device_name,paired_at,last_seen_at,proof_key,machine_id) VALUES (?1,?2,?3,?3,?4,?5)",
        params![id, name.unwrap_or_default(), now, key, machine],
    )?;
    Ok(Keyed { id, scopes: None })
}

fn retire(tx: &Transaction<'_>, machine: &str, now: i64) -> Result<(), AuthError> {
    const OLDER: &str = "(SELECT device_id FROM client_devices WHERE machine_id=?1 AND proof_key IS NOT NULL AND revoked_at IS NULL)";
    tx.execute(
        "DELETE FROM connect_devices WHERE key IN (SELECT proof_key FROM client_devices WHERE machine_id=?1 AND revoked_at IS NULL)",
        [machine],
    )?;
    for table in ["auth_sessions", "client_devices"] {
        tx.execute(
            &format!(
                "UPDATE {table} SET revoked_at=?2 WHERE revoked_at IS NULL AND device_id IN {OLDER}"
            ),
            params![machine, now],
        )?;
    }
    Ok(())
}

pub(super) fn narrow(
    tx: &Transaction<'_>,
    device: &str,
    grants: Option<&Grants>,
) -> Result<(), AuthError> {
    tx.execute(
        "UPDATE client_devices SET scopes=?2 WHERE device_id=?1",
        params![device, grants.map(Grants::encode)],
    )?;
    Ok(())
}

pub(super) fn end_agents(tx: &Transaction<'_>, machine: &str, now: i64) -> Result<(), AuthError> {
    tx.execute(
        "UPDATE client_devices SET revoked_at=?2 WHERE revoked_at IS NULL AND device_id IN
            (SELECT device_id FROM auth_sessions WHERE machine_id=?1 AND digest LIKE 'peer-session:%' AND revoked_at IS NULL)",
        params![machine, now],
    )?;
    tx.execute(
        "UPDATE auth_sessions SET revoked_at=?2 WHERE machine_id=?1 AND digest LIKE 'peer-session:%' AND revoked_at IS NULL",
        params![machine, now],
    )?;
    Ok(())
}

pub(super) fn remove(tx: &Transaction<'_>, device: &str, now: i64) -> Result<(), AuthError> {
    let (key, name, machine): (Option<String>, String, Option<String>) = tx
        .query_row(
            "UPDATE client_devices SET revoked_at=COALESCE(revoked_at,?2) WHERE device_id=?1 RETURNING proof_key,device_name,machine_id",
            params![device, now],
            |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?)),
        )
        .optional()?
        .ok_or(AuthError::Device)?;
    tx.execute(
        "UPDATE auth_sessions SET revoked_at=?2 WHERE device_id=?1 AND revoked_at IS NULL",
        params![device, now],
    )?;
    if let Some(key) = key {
        bar(tx, &key, named(&name), now)?;
    }
    if let Some(machine) = machine
        && !tx.query_row(
            "SELECT EXISTS(SELECT 1 FROM client_devices WHERE machine_id=?1 AND proof_key IS NOT NULL AND revoked_at IS NULL)",
            [&machine],
            |r| r.get(0),
        )?
    {
        end_agents(tx, &machine, now)?;
    }
    Ok(())
}

pub(super) fn remove_others(
    tx: &Transaction<'_>,
    current: Option<&str>,
    now: i64,
) -> Result<(), AuthError> {
    let kept = device_of(tx, current)?;
    let devices = tx
        .prepare(
            "SELECT device_id FROM client_devices WHERE revoked_at IS NULL AND device_id IS NOT ?1",
        )?
        .query_map([&kept], |r| r.get::<_, String>(0))?
        .collect::<Result<Vec<_>, _>>()?;
    for device in devices {
        remove(tx, &device, now)?;
    }
    tx.execute(
        "UPDATE auth_sessions SET revoked_at=COALESCE(revoked_at,?2) WHERE id IS NOT ?1",
        params![current, now],
    )?;
    Ok(())
}

pub(super) fn bar(
    tx: &Transaction<'_>,
    key: &str,
    name: Option<&str>,
    now: i64,
) -> Result<(), AuthError> {
    withdraw_grants(tx, Some(key), now)?;
    stand(tx, key, name, Standing::Removed, now)
}

fn device_of(conn: &Connection, session: Option<&str>) -> Result<Option<String>, AuthError> {
    Ok(conn
        .query_row(
            "SELECT device_id FROM auth_sessions WHERE id=?1",
            [session],
            |r| r.get(0),
        )
        .optional()?)
}

pub(super) fn listed(
    tx: &Transaction<'_>,
    current: Option<&str>,
    now: i64,
    online: &dyn Fn(&str) -> bool,
) -> Result<Vec<AccessDevice>, AuthError> {
    let current = device_of(tx, current)?;
    let mut live: HashMap<String, (Grants, bool)> = HashMap::new();
    let mut sessions = tx.prepare(
        "SELECT device_id,id,scopes,standard_access FROM auth_sessions WHERE revoked_at IS NULL AND expires_at>?1
         AND digest NOT LIKE 'peer-session:%' ORDER BY issued_at DESC,id",
    )?;
    let mut rows = sessions.query([now])?;
    while let Some(r) = rows.next()? {
        let connected = online(&r.get::<_, String>(1)?);
        let grants = stored(r.get(2)?, r.get(3)?)?;
        live.entry(r.get(0)?).or_insert((grants, false)).1 |= connected;
    }
    let mut devices = Vec::new();
    let mut query = tx.prepare(
        "SELECT d.device_id,d.device_name,d.paired_at,d.last_seen_at,d.scopes,d.machine_id,
            EXISTS(SELECT 1 FROM connect_devices c WHERE c.key=d.proof_key AND c.state='approved')
         FROM client_devices d WHERE d.revoked_at IS NULL ORDER BY d.paired_at,d.device_id",
    )?;
    let mut rows = query.query([])?;
    while let Some(r) = rows.next()? {
        let id: String = r.get(0)?;
        let account: bool = r.get(6)?;
        let held = live.remove(&id);
        if held.is_none() && !account {
            continue;
        }
        let limit = r
            .get::<_, Option<String>>(4)?
            .map(|raw| stored(raw, false))
            .transpose()?;
        let (grants, connected) = held.unwrap_or_else(|| (Grants::standard(), false));
        devices.push(AccessDevice {
            current: current.as_ref() == Some(&id),
            id,
            name: r.get(1)?,
            account,
            scopes: limit.unwrap_or(grants).scopes().to_vec(),
            added_at: r.get(2)?,
            last_seen_at: r.get(3)?,
            connected,
            machine_id: r.get(5)?,
        });
    }
    Ok(devices)
}

impl Store {
    pub(crate) fn remove_device(
        &self,
        current: Option<&str>,
        id: &str,
        now: i64,
    ) -> Result<(), AuthError> {
        let mut conn = self.conn.locked();
        let tx = conn.transaction()?;
        if device_of(&tx, current)?.as_deref() == Some(id) {
            return Err(AuthError::Scope);
        }
        remove(&tx, id, now)?;
        tx.commit()?;
        Ok(())
    }

    pub(crate) fn remove_key(&self, key: &str, now: i64) -> Result<(), AuthError> {
        let mut conn = self.conn.locked();
        let tx = conn.transaction()?;
        let device: Option<String> = tx
            .query_row(
                "SELECT device_id FROM client_devices WHERE proof_key=?1 AND revoked_at IS NULL",
                [key],
                |r| r.get(0),
            )
            .optional()?;
        match device {
            Some(device) => remove(&tx, &device, now)?,
            None if tx.query_row(
                "SELECT EXISTS(SELECT 1 FROM connect_devices WHERE key=?1)",
                [key],
                |r| r.get(0),
            )? =>
            {
                bar(&tx, key, None, now)?
            }
            None => return Err(AuthError::Device),
        }
        tx.commit()?;
        Ok(())
    }

    pub(crate) fn device_access(
        &self,
        current: Option<&str>,
        id: &str,
        grants: &Grants,
        now: i64,
    ) -> Result<(), AuthError> {
        let mut conn = self.conn.locked();
        let tx = conn.transaction()?;
        if grants.scopes().is_empty() || device_of(&tx, current)?.as_deref() == Some(id) {
            return Err(AuthError::Scope);
        }
        let standard = Grants::standard()
            .scopes()
            .iter()
            .all(|scope: &Scope| grants.contains(*scope));
        if tx.execute(
            "UPDATE client_devices SET scopes=?2 WHERE device_id=?1 AND revoked_at IS NULL",
            params![id, (!standard).then(|| grants.encode())],
        )? != 1
        {
            return Err(AuthError::Device);
        }
        tx.execute(
            "UPDATE auth_sessions SET scopes=?2,standard_access=?3 WHERE device_id=?1 AND revoked_at IS NULL AND expires_at>?4",
            params![id, grants.encode(), standard, now],
        )?;
        tx.commit()?;
        Ok(())
    }

    pub(crate) fn sharing(&self) -> Result<Sharing, AuthError> {
        let (enabled, agents): (bool, String) = self.conn.locked().query_row(
            "SELECT COALESCE(sharing,1),agents FROM connect_policy",
            [],
            |r| Ok((r.get(0)?, r.get(1)?)),
        )?;
        Ok(Sharing {
            enabled,
            agents: AgentPolicy::parse(&agents).ok_or(AuthError::Unavailable)?,
        })
    }

    pub(crate) fn configure_sharing(
        &self,
        enabled: Option<bool>,
        agents: Option<AgentPolicy>,
    ) -> Result<(), AuthError> {
        self.conn.locked().execute(
            "UPDATE connect_policy SET sharing=COALESCE(?1,sharing),agents=COALESCE(?2,agents)",
            params![enabled, agents.map(AgentPolicy::as_str)],
        )?;
        Ok(())
    }
}

#[cfg(test)]
mod tests;
