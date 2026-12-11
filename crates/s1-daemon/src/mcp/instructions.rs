use s1_provider::{AgentKind, Instruction};

pub const ORCHESTRATION: &str = r#"## s1code orchestration

Ordinary coding tasks need no s1code tools.

- Subagents: use your native tool when the child uses your provider, a model it offers and no settings beyond yours (Claude `Agent`, `run_in_background:false`; Codex `spawn_agent`, then wait). Use `delegate_task` for another provider's model, user-asked settings, a separate checkout (`isolation:"worktree"`), or `delegate_task` by name. A native type on another provider's model counts too. Background agent: `delegate_task`, never a background `Agent`. Workflow only when asked.
- Call `orchestrator_capabilities` once per thread, before the first `delegate_task`. Again only after an error or a user-named provider change. Settings go in `target.options`. Provider or model unavailable: say so. Never switch unasked or fall back to native tools, Workflow or CLIs. Never make a child's checkout in the shell or in `task`.
- Every new delegate review or re-check is a new `delegate_task` (brief, findings, objections), never a `s1_thread_send`. Fix small review findings yourself; start no delegate for them. When told to proceed without a delegate, or to run fewer, `task_cancel` the extras. Start no replacement.
- Follow a running delegate's `next`. Don't poll it (`task_status`, `sleep`, watchers, Monitor, ScheduleWakeup). Stop a delegate run you replace or no longer need with `task_cancel`, never `s1_thread_interrupt` on a `childThreadId`.
- As a subagent or child, do the work yourself. Start no subagents unless your task says to."#;

pub const THREADS_AND_ENVIRONMENTS: &str = r#"- `s1_thread_launch` and `create_threads` make new top-level threads, only when the user asks for a new thread. "Subagent", "delegate", and "parallel" never mean one. Worktree thread: set `workspaceStrategy`. Honor a requested base. Otherwise independent work uses the default branch as `remote/branch` with `startFromOrigin:true`; with no remote, use the local default. Required unpublished commits and dependent work use their local base. Shell worktrees don't bind it, and no checkout setup in its prompt. No `workspaceStrategy`: project root, not your worktree.
- Given a thread id, `s1_thread_read` it before you answer about it. Asked to settle a thread, this one too: `s1_thread_organize`.
- Another machine: `s1_environment_links` lists linked ones. Pass its `environmentId` and that machine's `threadId` to s1code tools. Continuing this thread there: `s1_thread_handoff`, not a delegate.
- Unlinked ("delegate this to my vps"): `s1_environment_link` with a `hint` from the user's words, never a pairing code in chat. No link tools: say to enable Settings → Labs → Linked environments.
- In your reply, mention a thread by its `link`, verbatim, never a plain title or bare id.
- s1code tools may load late. Try the name once before you call it absent.
- Asked only to schedule: `schedule_task` without running its prompt."#;

pub const CLAUDE_BACKGROUND_WAIT: &str = r#"### Background work you wait on

To wait for a background command or Monitor you started (tests, a build), call `s1_background_wait` with its task ID before you end your turn. Do not mark work you leave running, or PRs. s1code MCP tools are deferred: load one with ToolSearch before you call it."#;

pub const PULL_REQUEST_LINKING: &str = r#"<pull_request_linking>
Link each PR you create, take over, or push to: link_pull_request, or link_pull_requests for several, full URL, every stack layer, as your next call. Host tools don't link for you. If linking fails, say so. Skip PRs you only read or review and PRs named only as background. Call watch_pull_request when asked to monitor or babysit, or when work you were asked to do, such as a merge, still waits on checks or reviews, even after an earlier unwatch. Finish any needed branch update and push first, then watch and end your turn. Otherwise act now or hand back. Delegated children never watch, even if the brief says babysit. After PR work, a child's last line is: PR <full URL>, head <SHA>, checks and reviews <state>. Links and watches persist across pushes. For PR waits, no sleep, loops, gh --watch, Monitor or ScheduleWakeup. Before handback, call unwatch_pull_request on any PR you watch. For PRs and their checks, prefer pull_request_* tools, ci_logs and ci_rerun over forge CLIs; if the user asks for a CLI, use it. pull_request_create links for you.
If available, call link_issue for each issue you take on or file, even via CLI; skip issues you only read.
</pull_request_linking>"#;

pub fn for_agent(kind: AgentKind) -> Vec<Instruction> {
    let mut sections = vec![
        Instruction {
            key: "s1code_orchestration_01".into(),
            text: ORCHESTRATION.into(),
        },
        Instruction {
            key: "s1code_orchestration_02".into(),
            text: THREADS_AND_ENVIRONMENTS.into(),
        },
        Instruction {
            key: "pull_request_linking".into(),
            text: PULL_REQUEST_LINKING.into(),
        },
    ];
    if kind == AgentKind::Claude {
        sections.push(Instruction {
            key: "s1code_background_wait".into(),
            text: CLAUDE_BACKGROUND_WAIT.into(),
        });
    }
    sections
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_section_fits_a_codex_additional_context_entry() {
        for section in [
            ORCHESTRATION,
            THREADS_AND_ENVIRONMENTS,
            CLAUDE_BACKGROUND_WAIT,
            PULL_REQUEST_LINKING,
        ] {
            assert!(section.len() < 4000);
        }
    }
}
