use std::collections::HashMap;

use s1_protocol::ids::PostId;
use s1_protocol::workstream::feed::Vote;
use s1_protocol::workstream::folder::MemoryEvidence;

use super::workstreams::advance;
use super::*;

const EVIDENCE_SHOWN: usize = 12;

s1_protocol::string_enum! {
    pub enum LessonState {
        Pending => "pending",
        Raw => "raw",
    }
}

pub(crate) struct Evidence {
    pub told: bool,
    pub posts: Vec<MemoryEvidence>,
}

impl Store {
    pub(crate) fn cast_vote(
        &self,
        project: &ThreadId,
        post: &PostId,
        vote: Option<Vote>,
        state: Option<LessonState>,
    ) -> StoreResult<i64> {
        let conn = self.conn.locked();
        let turn = conn
            .query_row(
                "UPDATE workstream_posts SET lesson = CASE WHEN vote IS ?3 THEN lesson END,
                    told = CASE WHEN vote IS ?3 THEN told ELSE 0 END, vote = ?3,
                    lesson_state = ?4, lesson_turn = lesson_turn + 1
                 WHERE workstream_id = ?1 AND post_id = ?2 RETURNING lesson_turn",
                params![
                    project.as_str(),
                    post.as_str(),
                    vote.map(Vote::as_str),
                    state.map(LessonState::as_str)
                ],
                |r| r.get(0),
            )
            .optional()?
            .ok_or(StoreError::NotFound("post"))?;
        advance(&conn, project)?;
        Ok(turn)
    }

    pub(crate) fn lesson_waits(&self, post: &PostId, turn: i64) -> StoreResult<bool> {
        Ok(self.conn.locked().query_row(
            "SELECT EXISTS(SELECT 1 FROM workstream_posts
                WHERE post_id = ?1 AND lesson_turn = ?2 AND lesson_state = 'pending')",
            params![post.as_str(), turn],
            |r| r.get(0),
        )?)
    }

    pub(crate) fn finish_lesson(
        &self,
        project: &ThreadId,
        post: &PostId,
        turn: i64,
        lesson: Option<(&str, bool)>,
    ) -> StoreResult<()> {
        let conn = self.conn.locked();
        conn.execute(
            "UPDATE workstream_posts SET lesson_state = NULL, lesson = COALESCE(?3, lesson),
                told = COALESCE(?4, told)
             WHERE post_id = ?1 AND lesson_turn = ?2",
            params![
                post.as_str(),
                turn,
                lesson.map(|(text, _)| text),
                lesson.map(|(_, told)| told)
            ],
        )?;
        advance(&conn, project)?;
        Ok(())
    }

    pub(crate) fn keep_vote_raw(
        &self,
        project: &ThreadId,
        post: &PostId,
        turn: i64,
    ) -> StoreResult<()> {
        let conn = self.conn.locked();
        conn.execute(
            "UPDATE workstream_posts SET lesson_state = 'raw'
             WHERE post_id = ?1 AND lesson_turn = ?2",
            params![post.as_str(), turn],
        )?;
        advance(&conn, project)?;
        Ok(())
    }

    pub(crate) fn unfinished_lessons(&self) -> StoreResult<Vec<(ThreadId, PostId, i64)>> {
        row::list(
            &self.conn.locked(),
            "SELECT workstream_id, post_id, lesson_turn FROM workstream_posts
             WHERE lesson_state = 'pending'",
            [],
            |r| Ok((r.id(0)?, r.id(1)?, r.get(2)?)),
        )
    }

    pub(crate) fn lesson_posts(&self, project: &ThreadId, text: &str) -> StoreResult<u32> {
        Ok(self.conn.locked().query_row(
            "SELECT count(*) FROM workstream_posts WHERE workstream_id = ?1 AND lesson = ?2",
            params![project.as_str(), text],
            |r| r.get(0),
        )?)
    }

    pub(crate) fn evidence(&self, project: &ThreadId) -> StoreResult<HashMap<String, Evidence>> {
        let rows: Vec<(String, bool, MemoryEvidence)> = row::list(
            &self.conn.locked(),
            "SELECT lesson, told, post_id, title, vote, at FROM workstream_posts
             WHERE workstream_id = ?1 AND lesson IS NOT NULL AND vote IS NOT NULL ORDER BY at DESC",
            [project.as_str()],
            |r| {
                Ok((
                    r.get(0)?,
                    r.get(1)?,
                    MemoryEvidence {
                        post_id: r.id(2)?,
                        title: r.get(3)?,
                        vote: r.parsed(4, Vote::parse)?,
                        at: r.get(5)?,
                    },
                ))
            },
        )?;
        let mut found: HashMap<String, Evidence> = HashMap::new();
        for (text, told, post) in rows {
            let entry = found.entry(text).or_insert_with(|| Evidence {
                told: false,
                posts: Vec::new(),
            });
            entry.told |= told;
            if entry.posts.len() < EVIDENCE_SHOWN {
                entry.posts.push(post);
            }
        }
        Ok(found)
    }

    pub(crate) fn reword_lesson(
        &self,
        project: &ThreadId,
        old: &str,
        new: Option<&str>,
        told: bool,
    ) -> StoreResult<()> {
        self.conn.locked().execute(
            "UPDATE workstream_posts SET lesson = ?3, told = (told OR ?4) AND ?3 IS NOT NULL
             WHERE workstream_id = ?1 AND lesson = ?2",
            params![project.as_str(), old, new, told],
        )?;
        Ok(())
    }

    pub(crate) fn raw_votes(
        &self,
        project: &ThreadId,
        limit: u32,
    ) -> StoreResult<Vec<(Vote, String)>> {
        row::list(
            &self.conn.locked(),
            "SELECT vote, title FROM workstream_posts
             WHERE workstream_id = ?1 AND lesson_state = 'raw' AND vote IS NOT NULL
             ORDER BY at DESC LIMIT ?2",
            params![project.as_str(), limit],
            |r| Ok((r.parsed(0, Vote::parse)?, r.get(1)?)),
        )
    }
}

#[cfg(test)]
mod tests {
    use s1_protocol::workstream::feed::PostKind;

    use super::super::workstream_feed::tests::{post, project};
    use super::*;

    #[test]
    fn a_later_vote_makes_an_older_lesson_void() {
        let store = Store::open_in_memory().unwrap();
        let project = project(&store);
        let id = post(&store, &project, PostKind::Update, 1);
        let pending = Some(LessonState::Pending);
        let first = store
            .cast_vote(&project, &id, Some(Vote::Up), pending)
            .unwrap();
        let second = store
            .cast_vote(&project, &id, Some(Vote::Down), pending)
            .unwrap();
        assert!(!store.lesson_waits(&id, first).unwrap());
        store
            .finish_lesson(&project, &id, first, Some(("Late", false)))
            .unwrap();
        let shown = || store.post(&project, &id).unwrap().post;
        assert!(shown().learning && shown().lesson.is_none());
        store
            .finish_lesson(&project, &id, second, Some(("Numbers first", true)))
            .unwrap();
        let lesson = shown().lesson.unwrap();
        assert_eq!((lesson.told, lesson.posts), (true, 1));

        store.cast_vote(&project, &id, None, None).unwrap();
        assert_eq!((shown().vote, shown().lesson), (None, None));
    }

    #[test]
    fn posts_share_a_lesson_and_follow_its_new_words() {
        let store = Store::open_in_memory().unwrap();
        let project = project(&store);
        for at in 1..=2 {
            let id = post(&store, &project, PostKind::Update, at);
            let turn = store
                .cast_vote(&project, &id, Some(Vote::Up), Some(LessonState::Pending))
                .unwrap();
            store
                .finish_lesson(&project, &id, turn, Some(("Numbers first", false)))
                .unwrap();
        }
        assert_eq!(store.lesson_posts(&project, "Numbers first").unwrap(), 2);
        store
            .reword_lesson(
                &project,
                "Numbers first",
                Some("Lead with the number"),
                true,
            )
            .unwrap();
        let evidence = store.evidence(&project).unwrap();
        let entry = &evidence["Lead with the number"];
        assert_eq!((entry.posts.len(), entry.told), (2, true));
        store
            .reword_lesson(&project, "Lead with the number", None, true)
            .unwrap();
        assert!(store.evidence(&project).unwrap().is_empty());
    }
}
