use rusqlite::{OptionalExtension, Transaction, params};
use s1_protocol::attachment::{Attachment, AttachmentRejection};
use s1_protocol::model::Timestamp;

use super::row::{RowExt, from_db, to_db};
use super::{Store, StoreResult};
use crate::sync::LockExt;

const KEPT_MS: i64 = 24 * 60 * 60 * 1000;

pub(crate) struct Upload {
    pub attachment: Attachment,
    pub session: String,
    pub stored: bool,
    pub expires: Timestamp,
}

pub(crate) struct NewUpload<'a> {
    pub attachment: &'a Attachment,
    pub session: &'a str,
    pub token: Option<&'a str>,
    pub now: Timestamp,
    pub expires: Timestamp,
}

pub(crate) struct Room {
    pub files: u64,
    pub bytes: u64,
    pub disk: Option<u64>,
}

fn prune(tx: &Transaction<'_>, now: Timestamp) -> rusqlite::Result<usize> {
    tx.execute(
        "DELETE FROM attachment_uploads
         WHERE (stored_at IS NULL AND expires_at<=?1) OR stored_at<=?2",
        params![now, now.saturating_sub(KEPT_MS)],
    )
}

impl Store {
    pub(crate) fn begin_upload(
        &self,
        upload: NewUpload<'_>,
        room: &Room,
    ) -> StoreResult<Result<(), AttachmentRejection>> {
        let mut conn = self.conn.locked();
        let tx = conn.transaction()?;
        prune(&tx, upload.now)?;
        let (files, bytes) = tx.query_row(
            "SELECT count(*), COALESCE(sum(u.size_bytes),0)
             FROM attachment_uploads u JOIN auth_sessions s ON s.id=u.session_id
             WHERE s.device_id=(SELECT device_id FROM auth_sessions WHERE id=?1)",
            [upload.session],
            |row| Ok((row.unsigned(0)?, row.unsigned(1)?)),
        )?;
        let size = upload.attachment.size_bytes;
        if files >= room.files || bytes.saturating_add(size) > room.bytes {
            tx.commit()?;
            return Ok(Err(AttachmentRejection::Quota));
        }
        let promised: i64 = tx.query_row(
            "SELECT COALESCE(sum(size_bytes),0) FROM attachment_uploads WHERE stored_at IS NULL",
            [],
            |row| row.get(0),
        )?;
        let needed = from_db(promised).saturating_add(size);
        if room.disk.is_some_and(|free| free < needed) {
            tx.commit()?;
            return Ok(Err(AttachmentRejection::DiskFull));
        }
        tx.execute(
            "INSERT INTO attachment_uploads
             (attachment_id,token,session_id,attachment,size_bytes,expires_at)
             VALUES (?1,?2,?3,?4,?5,?6)",
            params![
                upload.attachment.id,
                upload.token,
                upload.session,
                serde_json::to_string(upload.attachment)?,
                to_db(size),
                upload.expires,
            ],
        )?;
        tx.commit()?;
        Ok(Ok(()))
    }

    pub(crate) fn upload(&self, token: &str, now: Timestamp) -> StoreResult<Option<Upload>> {
        Ok(self
            .conn
            .locked()
            .query_row(
                "SELECT attachment,session_id,stored_at IS NOT NULL,expires_at
                 FROM attachment_uploads WHERE token=?1 AND expires_at>?2",
                params![token, now],
                |row| {
                    Ok(Upload {
                        attachment: row.json(0)?,
                        session: row.get(1)?,
                        stored: row.get(2)?,
                        expires: row.get(3)?,
                    })
                },
            )
            .optional()?)
    }

    pub(crate) fn finish_upload(&self, id: &str, now: Timestamp) -> StoreResult<bool> {
        Ok(self.conn.locked().execute(
            "UPDATE attachment_uploads SET stored_at=?2 WHERE attachment_id=?1 AND stored_at IS NULL",
            params![id, now],
        )? == 1)
    }

    pub(crate) fn discard_upload(&self, id: &str, session: Option<&str>) -> StoreResult<bool> {
        let conn = self.conn.locked();
        let Some(session) = session else {
            conn.execute(
                "DELETE FROM attachment_uploads WHERE attachment_id=?1",
                [id],
            )?;
            return Ok(true);
        };
        Ok(conn.execute(
            "DELETE FROM attachment_uploads WHERE attachment_id=?1 AND session_id IN
             (SELECT id FROM auth_sessions WHERE device_id=
              (SELECT device_id FROM auth_sessions WHERE id=?2))",
            params![id, session],
        )? == 1)
    }

    pub(crate) fn may_claim(&self, id: &str, session: Option<&str>) -> StoreResult<bool> {
        let held: Option<bool> = self
            .conn
            .locked()
            .query_row(
                "SELECT u.stored_at IS NOT NULL AND (?2 IS NULL OR s.device_id IS
                 (SELECT device_id FROM auth_sessions WHERE id=?2))
                 FROM attachment_uploads u JOIN auth_sessions s ON s.id=u.session_id
                 WHERE u.attachment_id=?1",
                params![id, session],
                |row| row.get(0),
            )
            .optional()?;
        Ok(held.unwrap_or(true))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::remote::Proof;
    use crate::store::remote::Issue;
    use s1_protocol::attachment::AttachmentKind;
    use s1_protocol::remote::Grants;

    const ROOM: Room = Room {
        files: 3,
        bytes: 100,
        disk: None,
    };

    fn session(store: &Store, name: &str, key: &str) -> String {
        store
            .grant(
                name,
                &Default::default(),
                &Grants::standard(),
                0,
                300_000,
                None,
            )
            .unwrap();
        let proof = |step: &str| Proof {
            key: key.into(),
            jti: format!("{name}-{step}"),
            expires: 300_000,
        };
        store
            .exchange(Issue {
                code: name,
                label: name,
                digest: name,
                proof: Some(&proof("exchange")),
                requested: None,
                machine: None,
                ask: false,
                now: 0,
                expires: 1 << 40,
            })
            .unwrap();
        store
            .ticket(name, name, Some(&proof("ticket")), 0, 300_000, false)
            .unwrap();
        store
            .admit(name, Some(&proof("socket")), 0, false)
            .unwrap()
            .id
    }

    fn attachment(id: &str, size_bytes: u64) -> Attachment {
        Attachment {
            kind: AttachmentKind::Image,
            id: id.into(),
            name: "a.png".into(),
            mime_type: "image/png".into(),
            size_bytes,
            source: None,
        }
    }

    fn begin(
        store: &Store,
        id: &str,
        session: &str,
        size: u64,
        now: i64,
        room: &Room,
    ) -> Result<(), AttachmentRejection> {
        store
            .begin_upload(
                NewUpload {
                    attachment: &attachment(id, size),
                    session,
                    token: Some(&format!("token-{id}")),
                    now,
                    expires: now + 1000,
                },
                room,
            )
            .unwrap()
    }

    #[test]
    fn a_device_has_bounded_room_and_gets_it_back() {
        let store = Store::open_in_memory().unwrap();
        let laptop = session(&store, "laptop", "laptop");
        let phone = session(&store, "phone", "phone");
        assert_eq!(begin(&store, "a", &laptop, 60, 0, &ROOM), Ok(()));
        assert_eq!(
            begin(&store, "b", &laptop, 41, 0, &ROOM),
            Err(AttachmentRejection::Quota)
        );
        assert_eq!(begin(&store, "b", &laptop, 20, 0, &ROOM), Ok(()));
        assert_eq!(begin(&store, "c", &laptop, 20, 0, &ROOM), Ok(()));
        assert_eq!(
            begin(&store, "d", &laptop, 0, 0, &ROOM),
            Err(AttachmentRejection::Quota)
        );
        assert_eq!(begin(&store, "e", &phone, 60, 0, &ROOM), Ok(()));
        assert!(store.discard_upload("b", Some(&laptop)).unwrap());
        assert_eq!(begin(&store, "d", &laptop, 20, 0, &ROOM), Ok(()));
        assert_eq!(begin(&store, "f", &laptop, 60, 1000, &ROOM), Ok(()));
    }

    #[test]
    fn every_unfinished_upload_keeps_the_disk_it_will_need() {
        let store = Store::open_in_memory().unwrap();
        let laptop = session(&store, "laptop", "laptop");
        let disk = |free| Room {
            disk: Some(free),
            ..ROOM
        };
        assert_eq!(
            begin(&store, "a", &laptop, 10, 0, &disk(9)),
            Err(AttachmentRejection::DiskFull)
        );
        assert_eq!(begin(&store, "a", &laptop, 10, 0, &disk(10)), Ok(()));
        assert_eq!(
            begin(&store, "b", &laptop, 10, 0, &disk(19)),
            Err(AttachmentRejection::DiskFull)
        );
        assert!(store.finish_upload("a", 1).unwrap());
        assert_eq!(begin(&store, "b", &laptop, 10, 1, &disk(10)), Ok(()));
    }

    #[test]
    fn only_the_device_that_sent_a_file_claims_or_discards_it() {
        let store = Store::open_in_memory().unwrap();
        let laptop = session(&store, "laptop", "laptop");
        let renewed = session(&store, "laptop-again", "laptop");
        let phone = session(&store, "phone", "phone");
        begin(&store, "a", &laptop, 10, 0, &ROOM).unwrap();
        assert!(!store.may_claim("a", Some(&laptop)).unwrap());
        assert!(store.finish_upload("a", 1).unwrap());
        assert!(!store.finish_upload("a", 2).unwrap());
        assert!(store.may_claim("a", Some(&laptop)).unwrap());
        assert!(store.may_claim("a", Some(&renewed)).unwrap());
        assert!(store.may_claim("a", None).unwrap());
        assert!(!store.may_claim("a", Some(&phone)).unwrap());
        assert!(store.may_claim("never-recorded", Some(&phone)).unwrap());
        assert!(!store.discard_upload("a", Some(&phone)).unwrap());
        assert!(store.discard_upload("a", Some(&renewed)).unwrap());
        assert!(store.upload("token-a", 1).unwrap().is_none());
    }

    #[test]
    fn a_grant_ends_on_time() {
        let store = Store::open_in_memory().unwrap();
        let laptop = session(&store, "laptop", "laptop");
        begin(&store, "a", &laptop, 10, 0, &ROOM).unwrap();
        let held = store.upload("token-a", 999).unwrap().unwrap();
        assert_eq!((held.attachment.id.as_str(), held.stored), ("a", false));
        assert_eq!(held.session, laptop);
        assert!(store.upload("token-a", 1000).unwrap().is_none());
    }
}
