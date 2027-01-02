use std::collections::HashMap;

use s1_protocol::ids::{PostId, ProjectTaskId};
use s1_protocol::workstream::card::{PostCard, Topic};
use s1_protocol::workstream::event::Event;
use s1_protocol::workstream::feed::{
    Lesson, PostContext, PostKind, PostOption, Vote, WorkstreamFeed, WorkstreamPost,
};

use super::workstream_asks::close_decision;
use super::workstream_lessons::LessonState;
use super::workstreams::{advance, revision};
use super::*;

pub(crate) struct NewPost<'a> {
    pub thread: &'a ThreadId,
    pub kind: PostKind,
    pub title: &'a str,
    pub body: Option<&'a str>,
    pub files: &'a [String],
    pub pull_request: Option<&'a str>,
    pub options: &'a [PostOption],
    pub context: &'a PostContext,
    pub day: &'a str,
}

#[derive(Default)]
pub(crate) struct PostChange<'a> {
    pub title: Option<&'a str>,
    pub body: Option<&'a str>,
    pub files: Option<&'a [String]>,
    pub pull_request: Option<&'a str>,
    pub card: Option<&'a PostCard>,
    pub event: Option<&'a Event>,
}

pub(crate) struct Outside {
    pub title: String,
    pub day: String,
    pub at: Timestamp,
    pub topic: Option<Topic>,
    pub site: Option<String>,
    pub vote: Option<Vote>,
    pub opened: bool,
    pub discussed: bool,
    pub started: bool,
    pub seen: bool,
}

pub(crate) struct PullPost {
    pub post: PostId,
    pub pull_request: Option<String>,
    pub context: PostContext,
    pub at: Timestamp,
}

pub(crate) struct StoredPost {
    pub post: WorkstreamPost,
    pub files: Vec<String>,
    pub said: Vec<String>,
}

const POST: &str = "SELECT post_id, thread_id, kind, title, body, files, pull_request, options,
    answered, created_at, at, context, stepped, step_thread_id, vote, lesson, told, lesson_state,
    (SELECT count(*) FROM workstream_posts l
     WHERE l.workstream_id = p.workstream_id AND l.lesson = p.lesson), opened
    FROM workstream_posts p";

fn read_post(r: &Row<'_>) -> rusqlite::Result<StoredPost> {
    Ok(StoredPost {
        files: r.json(5)?,
        said: Vec::new(),
        post: WorkstreamPost {
            post_id: r.id(0)?,
            thread_id: r.id(1)?,
            kind: r.parsed(2, PostKind::parse)?,
            title: r.get(3)?,
            body: r.get(4)?,
            files: Vec::new(),
            pull_request: r.get(6)?,
            options: r.json(7)?,
            answered: r.get(8)?,
            created_at: r.get(9)?,
            at: r.get(10)?,
            context: r.json(11)?,
            stepped: r.get(12)?,
            opened: r.get(19)?,
            step_thread: r.id_opt(13)?,
            vote: r.parsed_opt(14, Vote::parse)?,
            lesson: read_lesson(r)?,
            learning: r.parsed_opt(17, LessonState::parse)? == Some(LessonState::Pending),
        },
    })
}

fn read_lesson(r: &Row<'_>) -> rusqlite::Result<Option<Lesson>> {
    let text: Option<String> = r.get(15)?;
    Ok(match text {
        Some(text) => Some(Lesson {
            text,
            told: r.get(16)?,
            posts: r.get(18)?,
        }),
        None => None,
    })
}

fn with_words(conn: &Connection, mut posts: Vec<StoredPost>) -> StoreResult<Vec<StoredPost>> {
    let wanted: Vec<&str> = posts.iter().map(|p| p.post.post_id.as_str()).collect();
    let rows: Vec<(PostId, String)> = row::list(
        conn,
        "SELECT post_id, text FROM workstream_replies
         WHERE post_id IN (SELECT value FROM json_each(?1)) ORDER BY reply_id",
        [serde_json::to_string(&wanted)?],
        |r| Ok((r.id(0)?, r.get(1)?)),
    )?;
    let mut said: HashMap<PostId, Vec<String>> = HashMap::new();
    for (post, text) in rows {
        said.entry(post).or_default().push(text);
    }
    for stored in &mut posts {
        stored.said = said.remove(&stored.post.post_id).unwrap_or_default();
    }
    Ok(posts)
}

impl Store {
    pub(crate) fn open_asks(&self, project: &ThreadId) -> StoreResult<Vec<StoredPost>> {
        row::list(
            &self.conn.locked(),
            &format!(
                "{POST} WHERE workstream_id = ?1 AND kind = 'ask' AND NOT answered ORDER BY at"
            ),
            [project.as_str()],
            read_post,
        )
    }

    pub(crate) fn asked_in(
        &self,
        project: &ThreadId,
        turn: &TurnId,
    ) -> StoreResult<Option<Timestamp>> {
        Ok(self
            .conn
            .locked()
            .prepare_cached(
                "SELECT t.started_at FROM turns t
                 WHERE t.turn_id = ?2 AND EXISTS(
                    SELECT 1 FROM workstream_posts p
                    WHERE p.workstream_id = ?1 AND p.thread_id = ?1 AND p.kind = 'ask'
                      AND p.created_at >= t.started_at)",
            )?
            .query_row([project.as_str(), turn.as_str()], |r| r.get(0))
            .optional()?)
    }

    pub(crate) fn add_post(
        &self,
        project: &ThreadId,
        new: &NewPost<'_>,
        at: Timestamp,
    ) -> StoreResult<PostId> {
        let mut conn = self.conn.locked();
        let tx = conn.transaction()?;
        let id = PostId::new();
        tx.execute(
            "INSERT INTO workstream_posts(post_id, workstream_id, thread_id, kind, title, body,
                files, pull_request, options, context, day, created_at, at)
             VALUES(?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?11, ?12, ?12)",
            params![
                id.as_str(),
                project.as_str(),
                new.thread.as_str(),
                new.kind.as_str(),
                new.title,
                new.body,
                serde_json::to_string(new.files)?,
                new.pull_request,
                serde_json::to_string(new.options)?,
                serde_json::to_string(new.context)?,
                new.day,
                at,
            ],
        )?;
        advance(&tx, project)?;
        tx.commit()?;
        Ok(id)
    }

    pub(crate) fn change_post(
        &self,
        project: &ThreadId,
        post: &PostId,
        change: &PostChange<'_>,
        moved: Option<(&str, Timestamp)>,
    ) -> StoreResult<()> {
        let mut conn = self.conn.locked();
        let tx = conn.transaction()?;
        let changed = tx.execute(
            "UPDATE workstream_posts SET title = COALESCE(?3, title),
                body = CASE WHEN ?4 IS NULL THEN body ELSE NULLIF(?4, '') END,
                files = COALESCE(?5, files), pull_request = COALESCE(?6, pull_request),
                day = COALESCE(?7, day), at = COALESCE(?8, at),
                context = CASE WHEN ?9 IS NULL THEN context
                    ELSE json_set(context, '$.card', json(?9)) END
             WHERE workstream_id = ?1 AND post_id = ?2",
            params![
                project.as_str(),
                post.as_str(),
                change.title,
                change.body,
                change.files.map(serde_json::to_string).transpose()?,
                change.pull_request,
                moved.map(|(day, _)| day),
                moved.map(|(_, at)| at),
                change.card.map(serde_json::to_string).transpose()?,
            ],
        )?;
        if changed == 0 {
            return Err(StoreError::NotFound("post"));
        }
        if change.event.is_some() || change.pull_request.is_some() {
            tx.execute(
                "UPDATE workstream_posts SET context = CASE WHEN ?2 IS NULL
                    THEN json_remove(context, '$.event')
                    ELSE json_remove(json_set(context, '$.event', json(?2)), '$.topic') END
                 WHERE post_id = ?1",
                params![
                    post.as_str(),
                    change.event.map(serde_json::to_string).transpose()?
                ],
            )?;
        }
        advance(&tx, project)?;
        tx.commit()?;
        Ok(())
    }

    pub(crate) fn join_posts(
        &self,
        project: &ThreadId,
        from: &PostId,
        into: &PostId,
    ) -> StoreResult<()> {
        let mut conn = self.conn.locked();
        let tx = conn.transaction()?;
        let ids = params![project.as_str(), from.as_str(), into.as_str()];
        let joined = tx.execute(
            "UPDATE workstream_posts AS kept SET
                title = iif(gone.at >= kept.at, gone.title, kept.title),
                body = iif(gone.at >= kept.at, gone.body, kept.body),
                files = iif(kept.files = '[]' OR (gone.at >= kept.at AND gone.files <> '[]'),
                    gone.files, kept.files),
                context = CASE WHEN json_type(gone.context, '$.card') IS NULL
                    OR (gone.at < kept.at AND json_type(kept.context, '$.card') IS NOT NULL)
                    THEN kept.context
                    ELSE json_set(kept.context, '$.card', json(gone.context -> '$.card')) END,
                day = iif(gone.at > kept.at, gone.day, kept.day), at = max(gone.at, kept.at),
                opened = kept.opened OR gone.opened, stepped = kept.stepped OR gone.stepped,
                step_thread_id = COALESCE(kept.step_thread_id, gone.step_thread_id),
                lesson = iif(kept.vote IS NULL, gone.lesson, kept.lesson),
                told = iif(kept.vote IS NULL, gone.told, kept.told),
                lesson_state = iif(kept.vote IS NULL,
                    iif(gone.lesson_state = 'pending', 'raw', gone.lesson_state), kept.lesson_state),
                vote = COALESCE(kept.vote, gone.vote)
             FROM workstream_posts AS gone
             WHERE kept.workstream_id = ?1 AND gone.workstream_id = ?1
                AND gone.post_id = ?2 AND kept.post_id = ?3",
            ids,
        )?;
        if joined == 0 {
            return Err(StoreError::NotFound("post"));
        }
        tx.execute(
            "UPDATE workstream_replies SET post_id = ?2 WHERE post_id = ?1",
            params![from.as_str(), into.as_str()],
        )?;
        tx.execute(
            "DELETE FROM workstream_posts WHERE workstream_id = ?1 AND post_id = ?2",
            params![project.as_str(), from.as_str()],
        )?;
        advance(&tx, project)?;
        tx.commit()?;
        Ok(())
    }

    pub(crate) fn remove_post(
        &self,
        project: &ThreadId,
        post: &PostId,
        by: Actor,
        at: Timestamp,
    ) -> StoreResult<Option<(u64, ThreadEvent)>> {
        let mut conn = self.conn.locked();
        let tx = conn.transaction()?;
        let status = match by {
            Actor::User => ItemStatus::Completed,
            Actor::Agent | Actor::System => ItemStatus::Cancelled,
        };
        let card = close_decision(&tx, project, post, status, at)?;
        tx.execute(
            "DELETE FROM workstream_posts WHERE workstream_id = ?1 AND post_id = ?2",
            params![project.as_str(), post.as_str()],
        )?;
        advance(&tx, project)?;
        tx.commit()?;
        Ok(card)
    }

    pub(crate) fn open_questions_of(&self, project: &ThreadId) -> StoreResult<Vec<PostId>> {
        row::ids(
            &self.conn.locked(),
            "SELECT post_id FROM workstream_posts
             WHERE workstream_id = ?1 AND thread_id = ?1 AND kind = 'ask' AND NOT answered",
            [project.as_str()],
        )
    }

    pub(crate) fn post(&self, project: &ThreadId, post: &PostId) -> StoreResult<StoredPost> {
        let conn = self.conn.locked();
        let found = row::list(
            &conn,
            &format!("{POST} WHERE workstream_id = ?1 AND post_id = ?2"),
            params![project.as_str(), post.as_str()],
            read_post,
        )?;
        with_words(&conn, found)?
            .pop()
            .ok_or(StoreError::NotFound("post"))
    }

    pub(crate) fn pull_posts(&self, project: &ThreadId) -> StoreResult<Vec<PullPost>> {
        row::list(
            &self.conn.locked(),
            "SELECT post_id, pull_request, context, at FROM workstream_posts
             WHERE workstream_id = ?1 AND kind = 'update'
                AND (pull_request IS NOT NULL OR context LIKE '%/pull/%')
             ORDER BY created_at, rowid",
            [project.as_str()],
            |r| {
                Ok(PullPost {
                    post: r.id(0)?,
                    pull_request: r.get(1)?,
                    context: r.json(2)?,
                    at: r.get(3)?,
                })
            },
        )
    }

    pub(crate) fn stuck_post(
        &self,
        project: &ThreadId,
        task: &ProjectTaskId,
    ) -> StoreResult<Option<PostId>> {
        Ok(self
            .conn
            .locked()
            .query_row(
                "SELECT post_id FROM workstream_posts
                 WHERE workstream_id = ?1 AND json_extract(context, '$.event.task_id') = ?2",
                params![project.as_str(), task.as_str()],
                |r| r.id(0),
            )
            .optional()?)
    }

    pub(crate) fn latest_post_of(&self, thread: &ThreadId) -> StoreResult<Option<StoredPost>> {
        let conn = self.conn.locked();
        let found = row::list(
            &conn,
            &format!("{POST} WHERE thread_id = ?1 ORDER BY at DESC, rowid DESC LIMIT 1"),
            [thread.as_str()],
            read_post,
        )?;
        Ok(with_words(&conn, found)?.pop())
    }

    pub(crate) fn newest_posts(
        &self,
        project: &ThreadId,
        limit: u32,
    ) -> StoreResult<Vec<StoredPost>> {
        let conn = self.conn.locked();
        let posts = row::list(
            &conn,
            &format!(
                "{POST} WHERE workstream_id = ?1 AND kind <> 'ask'
                   AND ifnull(json_extract(context, '$.topic'), '') NOT IN (
                     SELECT value FROM workstreams, json_each(muted_topics) WHERE thread_id = ?1)
                 ORDER BY at DESC, rowid DESC LIMIT ?2"
            ),
            params![project.as_str(), limit],
            read_post,
        )?;
        with_words(&conn, posts)
    }

    pub(crate) fn links(&self, project: &ThreadId) -> StoreResult<Vec<String>> {
        row::list(
            &self.conn.locked(),
            "SELECT DISTINCT coalesce(json_extract(context, '$.card.url'),
                json_extract(context, '$.link.url')) AS url
             FROM workstream_posts WHERE workstream_id = ?1 AND url IS NOT NULL",
            [project.as_str()],
            |r| r.get(0),
        )
    }

    pub(crate) fn feed_head(&self, project: &ThreadId) -> StoreResult<WorkstreamFeed> {
        let conn = self.conn.locked();
        let (seen_at, started_at) = conn.query_row(
            "SELECT seen_at, created_at FROM workstreams JOIN threads USING(thread_id)
             WHERE thread_id = ?1",
            [project.as_str()],
            |r| Ok((r.get(0)?, r.get(1)?)),
        )?;
        Ok(WorkstreamFeed {
            revision: revision(&conn, project)?,
            seen_at,
            started_at,
            ..Default::default()
        })
    }

    pub(crate) fn titles_on(&self, project: &ThreadId, day: &str) -> StoreResult<Vec<String>> {
        row::list(
            &self.conn.locked(),
            "SELECT title FROM workstream_posts
             WHERE workstream_id = ?1 AND day = ?2 AND kind <> 'ask' ORDER BY at, rowid",
            params![project.as_str(), day],
            |r| r.get(0),
        )
    }

    pub(crate) fn take_step(
        &self,
        project: &ThreadId,
        post: &PostId,
        chat: Option<&ThreadId>,
    ) -> StoreResult<()> {
        let conn = self.conn.locked();
        conn.execute(
            "UPDATE workstream_posts SET stepped = 1, step_thread_id = ?3
             WHERE workstream_id = ?1 AND post_id = ?2",
            params![project.as_str(), post.as_str(), chat.map(ThreadId::as_str)],
        )?;
        advance(&conn, project)?;
        Ok(())
    }

    pub(crate) fn open_post(&self, project: &ThreadId, post: &PostId) -> StoreResult<bool> {
        let conn = self.conn.locked();
        let opened = conn.execute(
            "UPDATE workstream_posts SET opened = 1
             WHERE workstream_id = ?1 AND post_id = ?2 AND NOT opened",
            params![project.as_str(), post.as_str()],
        )? > 0;
        if opened {
            advance(&conn, project)?;
        }
        Ok(opened)
    }

    pub(crate) fn outside_posts(&self, project: &ThreadId) -> StoreResult<Vec<Outside>> {
        row::list(
            &self.conn.locked(),
            "SELECT title, day, p.at, context, vote, opened, stepped,
                EXISTS(SELECT 1 FROM workstream_replies r WHERE r.post_id = p.post_id),
                p.at <= w.seen_at
             FROM workstream_posts p JOIN workstreams w ON w.thread_id = p.workstream_id
             WHERE workstream_id = ?1 AND json_extract(context, '$.topic') IS NOT NULL
             ORDER BY p.at, p.rowid",
            [project.as_str()],
            |r| {
                let context: PostContext = r.json(3)?;
                Ok(Outside {
                    title: r.get(0)?,
                    day: r.get(1)?,
                    at: r.get(2)?,
                    site: context.site(),
                    topic: context.topic,
                    vote: r.parsed_opt(4, Vote::parse)?,
                    opened: r.get(5)?,
                    started: r.get(6)?,
                    discussed: r.get(7)?,
                    seen: r.get(8)?,
                })
            },
        )
    }

    pub(crate) fn see_feed(&self, project: &ThreadId, at: Timestamp) -> StoreResult<bool> {
        Ok(self.conn.locked().execute(
            "UPDATE workstreams SET seen_at = ?2 WHERE thread_id = ?1 AND seen_at < ?2",
            params![project.as_str(), at],
        )? > 0)
    }

    pub(crate) fn add_reply(
        &self,
        project: &ThreadId,
        post: &PostId,
        text: &str,
        day: &str,
        at: Timestamp,
    ) -> StoreResult<()> {
        let mut conn = self.conn.locked();
        let tx = conn.transaction()?;
        tx.execute(
            "INSERT INTO workstream_replies(post_id, text, at) VALUES(?1, ?2, ?3)",
            params![post.as_str(), text, at],
        )?;
        tx.execute(
            "UPDATE workstream_posts SET answered = 1,
                day = iif(kind = 'ask', ?2, day), at = iif(kind = 'ask', ?3, at)
             WHERE post_id = ?1 AND kind IN ('ask', 'idea') AND NOT answered",
            params![post.as_str(), day, at],
        )?;
        advance(&tx, project)?;
        tx.commit()?;
        Ok(())
    }

    pub(crate) fn threads_awaiting_an_end(&self) -> StoreResult<Vec<ThreadId>> {
        row::ids(
            &self.conn.locked(),
            "SELECT DISTINCT thread_id FROM workstream_runs JOIN workstream_routines USING(routine_id)
             WHERE status = 'running' AND thread_id IS NOT NULL",
            [],
        )
    }

    pub(crate) fn summed_on(&self, project: &ThreadId) -> StoreResult<Option<String>> {
        Ok(self.conn.locked().query_row(
            "SELECT summed_on FROM workstreams WHERE thread_id = ?1",
            [project.as_str()],
            |r| r.get(0),
        )?)
    }

    pub(crate) fn mark_summed(&self, project: &ThreadId, day: &str) -> StoreResult<()> {
        self.conn.locked().execute(
            "UPDATE workstreams SET summed_on = ?2 WHERE thread_id = ?1",
            params![project.as_str(), day],
        )?;
        Ok(())
    }

    pub(crate) fn tidied_on(&self, project: &ThreadId) -> StoreResult<Option<String>> {
        Ok(self.conn.locked().query_row(
            "SELECT tidied_on FROM workstreams WHERE thread_id = ?1",
            [project.as_str()],
            |r| r.get(0),
        )?)
    }

    pub(crate) fn tidied_memory(&self, project: &ThreadId) -> StoreResult<Option<String>> {
        Ok(self.conn.locked().query_row(
            "SELECT tidied_memory FROM workstreams WHERE thread_id = ?1",
            [project.as_str()],
            |r| r.get(0),
        )?)
    }

    pub(crate) fn set_tidied_memory(&self, project: &ThreadId, text: &str) -> StoreResult<()> {
        self.conn.locked().execute(
            "UPDATE workstreams SET tidied_memory = ?2 WHERE thread_id = ?1",
            params![project.as_str(), text],
        )?;
        Ok(())
    }

    pub(crate) fn mark_tidied(&self, project: &ThreadId, day: &str) -> StoreResult<()> {
        self.conn.locked().execute(
            "UPDATE workstreams SET tidied_on = ?2 WHERE thread_id = ?1",
            params![project.as_str(), day],
        )?;
        Ok(())
    }
}

#[cfg(test)]
pub(super) mod tests {
    use super::*;
    use crate::store::fixtures::{make_project, new_thread};

    pub(in crate::store) fn project(store: &Store) -> ThreadId {
        let repo = store.create_project("/tmp/repo", "repo", None, 0).unwrap();
        let thread = store
            .create_thread(new_thread(repo.project_id), 0)
            .unwrap()
            .thread_id;
        make_project(store, &thread);
        thread
    }

    pub(in crate::store) fn post(
        store: &Store,
        project: &ThreadId,
        kind: PostKind,
        at: Timestamp,
    ) -> PostId {
        let new = NewPost {
            thread: project,
            kind,
            title: "A result",
            body: None,
            files: &[],
            pull_request: None,
            options: &[],
            context: &PostContext::default(),
            day: "2026-12-30",
        };
        store.add_post(project, &new, at).unwrap()
    }

    #[test]
    fn questions_stay_out_of_the_stream_and_the_unread_count() {
        let store = Store::open_in_memory().unwrap();
        let project = project(&store);
        let old = post(&store, &project, PostKind::Update, 1);
        let asked = post(&store, &project, PostKind::Ask, 2);
        let new = post(&store, &project, PostKind::Idea, 3);
        let ids = |posts: Vec<StoredPost>| -> Vec<PostId> {
            posts.into_iter().map(|p| p.post.post_id).collect()
        };
        assert_eq!(
            ids(store.newest_posts(&project, 1).unwrap()),
            std::slice::from_ref(&new)
        );
        assert_eq!(ids(store.newest_posts(&project, 9).unwrap()), [new, old]);
        assert_eq!(
            ids(store.open_asks(&project).unwrap()),
            std::slice::from_ref(&asked)
        );
        let unread = || store.thread(&project).unwrap().workstream.unwrap().unread;
        assert_eq!(unread(), 2);
        assert_eq!(store.titles_on(&project, "2026-12-30").unwrap().len(), 2);

        store
            .add_reply(&project, &asked, "Yes", "2026-12-30", 4)
            .unwrap();
        assert!(store.open_asks(&project).unwrap().is_empty());
        assert_eq!(unread(), 2);
        assert_eq!(store.post(&project, &asked).unwrap().said, ["Yes"]);
    }
}
