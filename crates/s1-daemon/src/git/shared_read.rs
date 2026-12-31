use std::collections::HashMap;
use std::sync::Mutex;

use futures::future::{BoxFuture, FutureExt, Shared, WeakShared};
use s1_protocol::RpcError;

use super::{Git, process};
use crate::sync::LockExt;

type Work<T> = BoxFuture<'static, Result<T, RpcError>>;

pub(super) struct SharedReads<T: Clone>(Mutex<HashMap<Git, Vec<WeakShared<Work<T>>>>>);

impl<T: Clone> Default for SharedReads<T> {
    fn default() -> Self {
        Self(Mutex::default())
    }
}

fn unfinished<T: Clone>(read: &WeakShared<Work<T>>) -> Option<Shared<Work<T>>> {
    read.upgrade().filter(|read| read.peek().is_none())
}

impl<T: Clone + Send + Sync + 'static> SharedReads<T> {
    pub(super) async fn read<W>(
        &self,
        git: &Git,
        work: impl FnOnce(Git) -> W,
    ) -> Result<T, RpcError>
    where
        W: Future<Output = Result<T, RpcError>> + Send + 'static,
    {
        let work = work(git.clone());
        if process::has_scoped_rules() {
            return work.await;
        }
        self.join(git, work).await
    }

    fn join(
        &self,
        git: &Git,
        work: impl Future<Output = Result<T, RpcError>> + Send + 'static,
    ) -> Shared<Work<T>> {
        let mut checkouts = self.0.locked();
        checkouts.retain(|_, reads| reads.iter().any(|read| unfinished(read).is_some()));
        let reads = checkouts.entry(git.clone()).or_default();
        let mut live = reads.iter().filter_map(unfinished);
        let read = match (live.next(), live.next()) {
            (Some(_), Some(next)) => return next,
            (Some(running), None) => async move {
                let _ = running.await;
                work.await
            }
            .boxed(),
            (None, _) => work.boxed(),
        }
        .shared();
        reads.retain(|read| unfinished(read).is_some());
        reads.extend(read.downgrade());
        read
    }
}

#[cfg(test)]
mod tests {
    use std::path::Path;
    use std::sync::Arc;

    use tokio::sync::{Semaphore, mpsc};

    use super::*;
    use crate::git::process::{REPOSITORY_HOOKS, RepositoryHooks};

    fn checkout(path: &str) -> Git {
        Git::new(Path::new(path), None)
    }

    #[tokio::test]
    async fn callers_during_a_read_share_the_one_that_starts_after_it() {
        let reads = SharedReads::default();
        let (closed, open) = (Arc::new(Semaphore::new(0)), Arc::new(Semaphore::new(1)));
        let (starts, mut started) = mpsc::unbounded_channel();
        let read = |path: &str, turn: u32, gate: &Arc<Semaphore>| {
            let (starts, gate) = (starts.clone(), gate.clone());
            reads.join(&checkout(path), async move {
                starts.send(turn).map_err(RpcError::internal)?;
                let _pass = gate.acquire().await.map_err(RpcError::internal)?;
                Ok(turn)
            })
        };
        let first = tokio::spawn(read("/shared", 1, &closed));
        assert_eq!(started.recv().await, Some(1));
        let second = tokio::spawn(read("/shared", 2, &closed));
        let third = tokio::spawn(read("/shared", 3, &closed));
        assert_eq!(read("/other", 4, &open).await, Ok(4));
        assert_eq!(started.recv().await, Some(4));
        closed.add_permits(1);
        assert_eq!(first.await.unwrap(), Ok(1));
        assert_eq!(second.await.unwrap(), Ok(2));
        assert_eq!(third.await.unwrap(), Ok(2));
        assert_eq!(read("/shared", 5, &open).await, Ok(5));
    }

    #[tokio::test]
    async fn a_cancelled_read_is_released_and_does_not_hold_up_the_next() {
        let reads = Arc::new(SharedReads::default());
        let held = Arc::new(());
        let (starts, mut started) = mpsc::unbounded_channel();
        let caller = tokio::spawn({
            let (reads, held) = (reads.clone(), held.clone());
            async move {
                let work = |_| async move {
                    let _held = held;
                    starts.send(()).map_err(RpcError::internal)?;
                    std::future::pending().await
                };
                reads.read(&checkout("/shared"), work).await
            }
        });
        assert_eq!(started.recv().await, Some(()));
        caller.abort();
        assert!(caller.await.unwrap_err().is_cancelled());
        assert_eq!(Arc::strong_count(&held), 1);
        let next = reads.read(&checkout("/shared"), |_| async { Ok(7) }).await;
        assert_eq!(next, Ok(7));
    }

    #[tokio::test]
    async fn a_failed_read_does_not_answer_the_next_caller() {
        let reads = SharedReads::default();
        let git = checkout("/shared");
        let failed = reads
            .read(&git, |_| async {
                Err::<u32, _>(RpcError::internal("gone"))
            })
            .await;
        assert!(failed.is_err());
        assert_eq!(reads.read(&git, |_| async { Ok(7) }).await, Ok(7));
    }

    #[tokio::test]
    async fn a_read_with_its_own_hook_rule_is_not_shared() {
        let reads = SharedReads::default();
        let rule = |_| async {
            REPOSITORY_HOOKS
                .try_with(|hooks| *hooks)
                .map_err(RpcError::internal)
        };
        let read = REPOSITORY_HOOKS
            .scope(RepositoryHooks::None, async {
                reads.read(&checkout("/shared"), rule).await
            })
            .await;
        assert_eq!(read, Ok(RepositoryHooks::None));
        assert!(reads.0.locked().is_empty());
    }
}
