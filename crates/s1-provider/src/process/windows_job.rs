use std::io;
use std::ops::{Deref, DerefMut};
use std::process::ExitStatus;
use std::sync::{Arc, Mutex, PoisonError, Weak};
use std::time::Duration;

use process_wrap::tokio::{ChildWrapper, resume_process};
use tokio::process::{Child, Command};
use win32job::{ExtendedLimitInfo, Job};

use s1_protocol::platform::CREATE_NO_WINDOW;

type SharedJob = Mutex<Option<Job>>;

fn close_job(job: &SharedJob) {
    job.lock().unwrap_or_else(PoisonError::into_inner).take();
}

pub struct GroupWatch(Weak<SharedJob>);

impl GroupWatch {
    pub fn kill(&self) {
        if let Some(job) = self.0.upgrade() {
            close_job(&job);
        }
    }

    pub fn kill_after(&self, grace: Duration) {
        let job = self.0.clone();
        tokio::spawn(async move {
            tokio::time::sleep(grace).await;
            if let Some(job) = job.upgrade() {
                close_job(&job);
            }
        });
    }
}

impl Drop for GroupWatch {
    fn drop(&mut self) {
        self.kill();
    }
}

pub struct AgentChild {
    inner: Child,
    job: Arc<SharedJob>,
}

impl AgentChild {
    pub async fn wait(&mut self) -> io::Result<ExitStatus> {
        let result = self.inner.wait().await;
        self.kill_group();
        result
    }

    pub fn try_wait(&mut self) -> io::Result<Option<ExitStatus>> {
        let result = self.inner.try_wait()?;
        if result.is_some() {
            self.kill_group();
        }
        Ok(result)
    }

    fn kill_group(&self) {
        close_job(&self.job);
    }

    #[cfg(test)]
    pub(super) async fn wait_for_leader(&mut self) -> io::Result<ExitStatus> {
        self.inner.wait().await
    }
}

impl Deref for AgentChild {
    type Target = Child;

    fn deref(&self) -> &Self::Target {
        &self.inner
    }
}

impl DerefMut for AgentChild {
    fn deref_mut(&mut self) -> &mut Self::Target {
        &mut self.inner
    }
}

pub fn spawn_agent(command: &mut Command) -> io::Result<AgentChild> {
    const CREATE_SUSPENDED: u32 = 0x0000_0004;
    let mut limits = ExtendedLimitInfo::new();
    limits.limit_kill_on_job_close();
    let job = Job::create_with_limit_info(&limits).map_err(io::Error::other)?;
    let mut child = command
        .creation_flags(CREATE_NO_WINDOW | CREATE_SUSPENDED)
        .kill_on_drop(true)
        .spawn()?;
    if let Err(error) = assign_and_resume(&job, &child) {
        let _ = child.start_kill();
        return Err(error);
    }
    Ok(AgentChild {
        inner: child,
        job: Arc::new(Mutex::new(Some(job))),
    })
}

fn assign_and_resume(job: &Job, child: &Child) -> io::Result<()> {
    use std::os::windows::io::AsRawHandle;
    let handle = child
        .process_handle()
        .ok_or_else(|| io::Error::other("missing spawned process handle"))?;
    job.assign_process(handle.as_raw_handle() as isize)
        .map_err(io::Error::other)?;
    resume_process(handle)
}

pub fn spawn_watched(command: &mut Command) -> io::Result<(AgentChild, GroupWatch)> {
    let child = spawn_agent(command)?;
    let watch = GroupWatch(Arc::downgrade(&child.job));
    Ok((child, watch))
}

pub async fn stop_group(child: &mut AgentChild, _grace: Duration) {
    child.kill_group();
    if let Err(error) = child.wait().await {
        tracing::warn!(%error, "could not wait for terminated process group");
    }
}
