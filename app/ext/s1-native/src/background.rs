use std::cell::RefCell;

use futures::channel::mpsc::{UnboundedReceiver, UnboundedSender, unbounded};
use futures::future::{AbortHandle, LocalBoxFuture, abortable};
use futures::{FutureExt, StreamExt};
use nsh_core::element::Owner;
use nsh_core::prelude::spawn;

type Job = LocalBoxFuture<'static, ()>;

thread_local! {
    static QUEUE: RefCell<Queue> = RefCell::default();
}

pub struct Running(AbortHandle);

impl Running {
    pub fn cancel(self) {
        self.0.abort();
    }
}

struct Queue {
    jobs: UnboundedSender<Job>,
    unserved: Option<UnboundedReceiver<Job>>,
}

impl Default for Queue {
    fn default() -> Self {
        let (jobs, unserved) = unbounded();
        Self {
            jobs,
            unserved: Some(unserved),
        }
    }
}

impl Queue {
    fn reopen(&mut self) {
        if self.jobs.is_closed() {
            *self = Self::default();
        }
    }

    fn push(&mut self, job: impl Future<Output = ()> + 'static) -> Running {
        self.reopen();
        let (job, handle) = abortable(job);
        let job = job.map(|_| ()).boxed_local();
        if let Err(error) = self.jobs.unbounded_send(job) {
            eprintln!("background work was refused: {error}");
        }
        Running(handle)
    }

    fn take(&mut self) -> Option<UnboundedReceiver<Job>> {
        self.reopen();
        self.unserved.take()
    }
}

pub fn run(job: impl Future<Output = ()> + 'static) -> Running {
    QUEUE.with_borrow_mut(|queue| queue.push(job))
}

pub fn serve() {
    let Some(jobs) = QUEUE.with_borrow_mut(Queue::take) else {
        return;
    };
    Owner::detached().run(|| {
        spawn(work(jobs, |job| {
            Owner::detached().run(|| spawn(job));
        }))
    });
}

#[cfg(test)]
pub fn run_queued() {
    let mut pool = futures::executor::LocalPool::new();
    let spawner = pool.spawner();
    QUEUE.with_borrow_mut(|queue| {
        let Some(jobs) = &mut queue.unserved else {
            return;
        };
        while let Some(Some(job)) = jobs.next().now_or_never() {
            futures::task::LocalSpawnExt::spawn_local(&spawner, job).unwrap();
        }
    });
    pool.run_until_stalled();
}

async fn work(mut jobs: UnboundedReceiver<Job>, start: impl Fn(Job)) {
    while let Some(job) = jobs.next().await {
        start(job);
    }
}

#[cfg(test)]
mod tests {
    use std::cell::Cell;
    use std::rc::Rc;

    use futures::channel::oneshot;
    use futures::executor::LocalPool;
    use futures::task::LocalSpawnExt;

    use super::*;

    fn serve_on(pool: &LocalPool, queue: &mut Queue) {
        let jobs = queue.take().unwrap();
        let spawner = pool.spawner();
        pool.spawner()
            .spawn_local(work(jobs, move |job| spawner.spawn_local(job).unwrap()))
            .unwrap();
    }

    #[test]
    fn work_queued_before_the_engine_serves_it_still_runs() {
        let mut pool = LocalPool::new();
        let mut queue = Queue::default();
        let ran = Rc::new(Cell::new(0));
        let first = ran.clone();
        queue.push(async move { first.set(first.get() + 1) });
        serve_on(&pool, &mut queue);
        let second = ran.clone();
        queue.push(async move { second.set(second.get() + 1) });
        pool.run_until_stalled();
        assert_eq!(ran.get(), 2);
        assert!(queue.take().is_none());
    }

    #[test]
    fn one_waiting_job_does_not_hold_up_the_next_and_can_be_cancelled() {
        let mut pool = LocalPool::new();
        let mut queue = Queue::default();
        serve_on(&pool, &mut queue);
        let (release, held) = oneshot::channel::<()>();
        let finished = Rc::new(Cell::new(false));
        let done = finished.clone();
        let waiting = queue.push(async move {
            held.await.unwrap();
            done.set(true);
        });
        let ran = Rc::new(Cell::new(false));
        let next = ran.clone();
        queue.push(async move { next.set(true) });
        pool.run_until_stalled();
        assert!(ran.get());
        waiting.cancel();
        pool.run_until_stalled();
        assert!(release.send(()).is_err());
        assert!(!finished.get());
    }

    #[test]
    fn work_is_kept_for_the_next_engine_after_one_stops() {
        let mut queue = Queue::default();
        {
            let mut pool = LocalPool::new();
            serve_on(&pool, &mut queue);
            pool.run_until_stalled();
        }
        let ran = Rc::new(Cell::new(false));
        let next = ran.clone();
        queue.push(async move { next.set(true) });
        let mut pool = LocalPool::new();
        serve_on(&pool, &mut queue);
        pool.run_until_stalled();
        assert!(ran.get());
    }
}
