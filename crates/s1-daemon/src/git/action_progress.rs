use std::path::Path;
use std::sync::Mutex;

use s1_protocol::git_action::{
    GitActionProgressEvent, GitActionProgressKind, GitActionProgressLabel, GitActionProgressPhase,
    GitRunStackedActionResult, GitStackedAction,
};
use s1_protocol::{ErrorCode, RpcError, ThreadEvent, ThreadId, now_ms};

use crate::engine::Engine;
use crate::sync::LockExt;

pub(super) struct ActionProgress<'a> {
    engine: &'a Engine,
    thread: ThreadId,
    cwd: String,
    action_id: String,
    action: GitStackedAction,
    phase: Mutex<Option<(GitActionProgressPhase, GitActionProgressLabel)>>,
}

impl<'a> ActionProgress<'a> {
    pub(super) fn start(
        engine: &'a Engine,
        thread: Option<&ThreadId>,
        cwd: &Path,
        action_id: &str,
        action: GitStackedAction,
        phases: Vec<GitActionProgressPhase>,
    ) -> Result<Option<Self>, RpcError> {
        let id = action_id.trim();
        if id.is_empty() || id.len() > 128 || id.chars().any(char::is_control) {
            return Err(RpcError::new(ErrorCode::InvalidParams).with("field", "action_id"));
        }
        let Some(thread) = thread else {
            return Ok(None);
        };
        let progress = Self {
            engine,
            thread: thread.clone(),
            cwd: cwd.to_string_lossy().into_owned(),
            action_id: id.to_owned(),
            action,
            phase: Mutex::default(),
        };
        progress.emit(GitActionProgressKind::ActionStarted { phases });
        Ok(Some(progress))
    }

    pub(super) fn emit(&self, progress: GitActionProgressKind) {
        let event = ThreadEvent::GitActionProgress {
            progress: Box::new(GitActionProgressEvent {
                action_id: self.action_id.clone(),
                cwd: self.cwd.clone(),
                action: self.action,
                progress,
            }),
        };
        match self
            .engine
            .store()
            .append_git_progress(&self.thread, &event, now_ms())
        {
            Ok(seq) => self.engine.hub().publish_thread(&self.thread, seq, &event),
            Err(err) => tracing::error!(thread = %self.thread, "Git progress append failed: {err}"),
        }
    }

    pub(super) fn phase(&self, phase: GitActionProgressPhase, label: GitActionProgressLabel) {
        let previous = self.phase.locked().replace((phase, label));
        if previous != Some((phase, label)) {
            self.emit(GitActionProgressKind::PhaseStarted { phase, label });
        }
    }

    pub(super) fn finish(&self, result: &Result<GitRunStackedActionResult, RpcError>) {
        let event = match result {
            Ok(result) => GitActionProgressKind::ActionFinished {
                result: result.clone(),
            },
            Err(error) => {
                let mut error = error.clone();
                error.params.remove("stdout");
                error.params.remove("stderr");
                let created_branch = error
                    .params
                    .get("created_branch")
                    .and_then(serde_json::Value::as_str)
                    .map(str::to_owned);
                GitActionProgressKind::ActionFailed {
                    phase: self.phase.locked().map(|(phase, _)| phase),
                    error,
                    created_branch,
                }
            }
        };
        self.emit(event);
    }
}
