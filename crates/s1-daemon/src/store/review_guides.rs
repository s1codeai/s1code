use super::{Store, StoreResult};
use crate::sync::LockExt;
use rusqlite::{OptionalExtension, params};
use s1_protocol::forge_list::ForgeListTarget;
use s1_protocol::review_guide::ReviewGuide;

impl Store {
    pub(crate) fn review_guide(
        &self,
        target: &ForgeListTarget,
        head: Option<&str>,
    ) -> StoreResult<Option<ReviewGuide>> {
        let json: Option<String> = self
            .conn
            .locked()
            .query_row(
                "SELECT guide_json FROM review_guides WHERE host=?1 AND repository=?2 AND number=?3
             ORDER BY head_sha=?4 DESC, generated_at DESC LIMIT 1",
                params![target.host, target.repository, target.number.get(), head],
                |row| row.get(0),
            )
            .optional()?;
        Ok(json.map(|json| serde_json::from_str(&json)).transpose()?)
    }

    pub(crate) fn save_review_guide(
        &self,
        target: &ForgeListTarget,
        guide: &ReviewGuide,
    ) -> StoreResult<()> {
        self.conn.locked().execute(
            "INSERT OR REPLACE INTO review_guides(host,repository,number,head_sha,generated_at,guide_json)
             VALUES(?1,?2,?3,?4,?5,?6)",
            params![target.host, target.repository, target.number.get(), guide.head_sha,
                guide.generated_at, serde_json::to_string(guide)?],
        )?;
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn prefers_the_matching_head_across_restarts_and_falls_back_to_the_latest_guide() {
        let temp = tempfile::tempdir().unwrap();
        let db = temp.path().join("guide.db");
        let mut target: ForgeListTarget = serde_json::from_value(json!({
            "project_id":"prj_example","host":"github.com","repository":"s1-test/demo","number":1
        }))
        .unwrap();
        let store = Store::open(&db).unwrap();
        let guide = |sha: &str, generated_at| ReviewGuide {
            head_sha: sha.to_owned(),
            generated_at,
            agent_id: "fake".into(),
            model_id: "fake-text".into(),
            stops: vec![],
        };
        store
            .save_review_guide(&target, &guide("first", 1))
            .unwrap();
        store.save_review_guide(&target, &guide("next", 2)).unwrap();
        drop(store);
        let store = Store::open(&db).unwrap();
        target.repository.make_ascii_uppercase();
        assert_eq!(
            store.review_guide(&target, Some("first")).unwrap(),
            Some(guide("first", 1))
        );
        assert_eq!(
            store.review_guide(&target, Some("unseen")).unwrap(),
            Some(guide("next", 2))
        );
        target.host = "other.example".into();
        assert_eq!(store.review_guide(&target, Some("first")).unwrap(), None);
    }
}
