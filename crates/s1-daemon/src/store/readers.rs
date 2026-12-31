use super::*;

const READERS: usize = 4;

pub(super) fn open(writer: &Connection) -> rusqlite::Result<Vec<Mutex<Connection>>> {
    let Some(path) = writer.path().filter(|path| !path.is_empty()) else {
        return Ok(Vec::new());
    };
    let journal: String = writer.pragma_query_value(None, "journal_mode", |row| row.get(0))?;
    if !journal.eq_ignore_ascii_case("wal") {
        return Ok(Vec::new());
    }
    (0..READERS)
        .map(|_| {
            let reader =
                Connection::open_with_flags(path, rusqlite::OpenFlags::SQLITE_OPEN_READ_ONLY)?;
            reader.busy_timeout(std::time::Duration::from_secs(5))?;
            Ok(Mutex::new(reader))
        })
        .collect()
}

pub(crate) struct TimelineReader<'a>(pub(super) &'a Connection);

impl TimelineReader<'_> {
    pub(crate) fn thread(&self, id: &ThreadId) -> StoreResult<ThreadSummary> {
        threads::read_thread(self.0, id)
    }
}

impl Store {
    pub(crate) fn read_timeline<T>(
        &self,
        read: impl FnOnce(TimelineReader<'_>) -> StoreResult<T>,
    ) -> StoreResult<T> {
        let mut conn = self
            .readers
            .iter()
            .find_map(|reader| reader.try_lock().ok())
            .unwrap_or_else(|| self.readers.first().unwrap_or(&self.conn).locked());
        let tx = conn.transaction()?;
        let result = read(TimelineReader(&tx))?;
        tx.commit()?;
        Ok(result)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_long_history_read_and_a_new_snapshot_leave_the_writer_free_and_see_consistent_rows() {
        let home = tempfile::tempdir().unwrap();
        let store = Store::open(&Store::path(home.path())).unwrap();
        let project = store.create_project("/w", "w", None, 1).unwrap();
        let chat = store
            .create_thread(fixtures::new_thread(project.project_id), 2)
            .unwrap();
        let id = &chat.thread_id;
        let title = |reader: &TimelineReader<'_>| reader.thread(id).unwrap().title;
        store
            .read_timeline(|earlier| {
                assert_eq!(title(&earlier), chat.title);
                assert!(
                    store.conn.try_lock().is_ok(),
                    "history took the writer lock"
                );
                assert!(earlier.0.is_readonly(rusqlite::MAIN_DB).unwrap());
                let mut change = ThreadUpdateParams::new(id.clone());
                change.title = Some("visible on the next read".into());
                store.update_thread(&change, None, 3)?;
                store.read_timeline(|recent| {
                    assert_eq!(title(&recent), "visible on the next read");
                    assert!(store.conn.try_lock().is_ok());
                    assert_eq!(title(&earlier), chat.title);
                    Ok(())
                })?;
                Ok(())
            })
            .unwrap();
        let current = store.read_timeline(|reader| Ok(title(&reader))).unwrap();
        assert_eq!(current, "visible on the next read");
    }
}
