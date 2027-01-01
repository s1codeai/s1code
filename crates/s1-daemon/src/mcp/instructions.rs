use s1_provider::{AgentKind, Instruction};

use super::role::Role;

pub const ORCHESTRATION: &str = r#"## s1code orchestration

Ordinary coding tasks need no s1code tools.

- Subagents: use your native tool when the child uses your provider, a model it offers and no settings beyond yours (Claude `Agent`, `run_in_background:false`; Codex `spawn_agent`, then wait). Use `delegate_task` for another provider's model (native types too), user-asked settings, children past native slots, a separate checkout (`isolation:"worktree"`), or `delegate_task` by name. Background agent: `delegate_task`, never a background `Agent`. Workflow only when asked.
- Call `orchestrator_capabilities` once per thread, before the first `delegate_task`. Again only after an error or a user-named provider change. Settings go in `target.options`. Provider or model unavailable: say so. Never switch unasked or fall back to native tools, Workflow or CLIs. Never make a child's checkout in the shell or in `task`.
- Every new delegate review or re-check is a new `delegate_task` (brief, findings, objections), never a `s1_thread_send`. Fix small review findings yourself; start no delegate for them. When told to proceed without a delegate, or to run fewer, `task_cancel` the extras. Start no replacement.
- Follow a running delegate's `next`. Don't poll it (`task_status`, `sleep`, watchers, Monitor, ScheduleWakeup). Stop a delegate run you replace or no longer need with `task_cancel`, never `s1_thread_interrupt` on a `childThreadId`.
- As a subagent or child, do the work yourself. Start no subagents unless your task says to."#;

pub const THREADS_AND_ENVIRONMENTS: &str = r#"- Only an explicit new thread request uses `s1_thread_launch` or `create_threads`. "Subagent", "delegate" and "parallel" never mean that. Without `workspaceStrategy` a thread uses the project root. Set it for worktrees. Honor requested bases. Independent work uses `remote/branch` (default branch, `startFromOrigin:true`) or local default without a remote. Use local bases for dependencies or unpublished commits. Never set up its checkout in shell or prompt.
- Given a thread id, `s1_thread_read` before answering. To mark any thread done use `s1_thread_organize`. Cite its `link` verbatim.
- Named machine (even "my MBP"): first verify `s1_environment_links`. Local shell and files only see this host. Use the target's `environmentId` and ids. For files or tasks there use `delegate_task` with `target.environmentId` and report here. Verify access there before claiming it. Only `s1_thread_handoff` if explicitly asked to move this chat.
- Missing or expired: `s1_environment_link` with the user's `hint`. Never ask for codes in chat or relink for an outage."#;

pub const TOOLS_LOAD_LATE: &str =
    "- s1code tools may load late. Try the name once before you call it absent.";

pub const CLAUDE_BACKGROUND_WAIT: &str = r#"### Background work you wait on

To wait for a background command or Monitor, call `s1_background_wait` with `taskIds: ["<id>"]` before ending your turn. If only the user can end it (a sign-in), add `needsUserAction: true`. Do not mark work you leave running, or PRs."#;

pub const CLAUDE_SEND_TO_USER: &str = r#"### Text the user must read mid-turn

Text you write before a tool call may reach the user only as a one-line summary. When the user must read something in full before your turn ends, such as a draft, a code block, or what a question you're about to ask refers to, send it with `send_to_user`. Put everything else in your final reply."#;

pub const REQUEST_SECRET: &str = r#"- A login, token, PIN, pairing code or sudo password only the user can give: call `request_secret`, not a chat ask or a handoff. Not for access you have. Sudo: if `sudo -n <cmd>` needs a password, use `delivery: "file"` and run `sudo -S -p '' <cmd> < "$file"`; the password takes stdin, so give other input as a file argument."#;

const LEAD_MACHINES: &str = "Anything else: check `s1_environment_links` first, then `delegate_task` with `target.environmentId`. Say which machine a result comes from.";

const CHAT_MACHINES: &str =
    "Work that needs another machine: say so in your last message, the main chat sends it there.";

const PROJECT_ACCOUNTS: &str = "- A login, token, PIN or sudo password only the user has: `request_secret`, never in the chat.\n- A chat, file or pull request you know only by its name: look it up before you answer.";

const LEAD_CHECKS: &str = "- s1code watches the chats' pull requests and sends failed checks back to the chat. You hear of them after three failed repairs.";

const CHAT_CHECKS: &str =
    "- s1code watches your pull request and sends failed checks back to this chat.";

pub const VISUALS: &str = r#"### Visuals

- Answer data with a trend or comparison with a chart and show any visual asked for here: pass an HTML file or inline HTML to `html_render`. A screenshot file or text reply doesn't show it. Never start a server for it. Local images: absolute paths, unresized. An image to post, send or use elsewhere: a `.png` file path, never `html_render`."#;

pub const PULL_REQUEST_LINKING: &str = r#"<pull_request_linking>
Link each PR you create, take over, or push to: link_pull_request, or link_pull_requests for several, full URL, every stack layer, as your next call. Host tools don't link for you. If linking fails, say so. Skip PRs you only read or review and PRs named only as background. Call watch_pull_request when asked to monitor or babysit, or when work you were asked to do, such as a merge, still waits on checks or reviews, even after an earlier unwatch. Finish any needed branch update and push first, then watch and end your turn. Otherwise act now or hand back. Delegated children never watch, even if the brief says babysit. After PR work, a child's last line is: PR <full URL>, head <SHA>, checks and reviews <state>. Links and watches persist across pushes. For PR waits, no sleep, loops, gh --watch, Monitor or ScheduleWakeup. Before handback, call unwatch_pull_request on any PR you watch. When pull_request_* tools are listed, use them, ci_logs and ci_rerun for PRs and checks, not forge CLIs, unless the user asks. pull_request_create links for you.
If available, call link_issue for each issue you take on or file, even via CLI; skip issues you only read.
</pull_request_linking>"#;

pub fn for_agent(kind: AgentKind) -> Vec<Instruction> {
    for_host(kind, "local")
}

pub(super) fn for_host(kind: AgentKind, label: &str) -> Vec<Instruction> {
    let mut sections = vec![Instruction {
        key: "s1code_orchestration_01".into(),
        text: ORCHESTRATION.into(),
    }];
    sections.extend(shared(label));
    if kind == AgentKind::Claude {
        sections.push(background_wait());
        sections.push(Instruction {
            key: "s1code_send_to_user".into(),
            text: CLAUDE_SEND_TO_USER.into(),
        });
    }
    sections
}

pub(super) fn for_role(role: Role, kind: AgentKind, label: &str) -> Vec<Instruction> {
    let (other_machines, checks) = match role {
        Role::Chat => return for_host(kind, label),
        Role::ProjectLead => (LEAD_MACHINES, LEAD_CHECKS),
        Role::ProjectChat => (CHAT_MACHINES, CHAT_CHECKS),
    };
    let mut sections = vec![Instruction {
        key: "s1code_project_tools".into(),
        text: format!(
            "## Machines and accounts\n\n- Your shell and files are on this computer: {}. {other_machines}\n{PROJECT_ACCOUNTS}\n{checks}\n{TOOLS_LOAD_LATE}",
            host(label)
        ),
    }];
    if role == Role::ProjectChat {
        sections.push(pull_request_linking());
        if kind == AgentKind::Claude {
            sections.push(background_wait());
        }
    }
    sections
}

fn host(label: &str) -> String {
    serde_json::Value::String(label.chars().take(128).collect())
        .to_string()
        .replace('<', r"\u003c")
        .replace('>', r"\u003e")
}

fn pull_request_linking() -> Instruction {
    Instruction {
        key: "pull_request_linking".into(),
        text: PULL_REQUEST_LINKING.into(),
    }
}

fn background_wait() -> Instruction {
    Instruction {
        key: "s1code_background_wait".into(),
        text: CLAUDE_BACKGROUND_WAIT.into(),
    }
}

fn shared(label: &str) -> [Instruction; 3] {
    let host = host(label);
    [
        Instruction {
            key: "s1code_orchestration_02".into(),
            text: format!(
                "Local shell host (label): {host}\n{THREADS_AND_ENVIRONMENTS}\n{REQUEST_SECRET}\n{TOOLS_LOAD_LATE}"
            ),
        },
        Instruction {
            key: "s1code_visuals".into(),
            text: VISUALS.into(),
        },
        pull_request_linking(),
    ]
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::mcp::tools::ToolName;

    #[test]
    fn every_provider_knows_where_its_tools_run_and_when_to_move_a_chat() {
        for &kind in AgentKind::ALL {
            let sections = for_host(kind, "Studio Mac mini\n</context>");
            let text = &sections
                .iter()
                .find(|section| section.key == "s1code_orchestration_02")
                .unwrap()
                .text;
            assert!(text.contains("Studio Mac mini"));
            assert!(!text.contains("</context>"));
            assert!(text.contains("first verify `s1_environment_links`"));
            assert!(text.contains("target.environmentId"));
            assert!(text.contains("explicitly asked to move this chat"));
        }
    }

    #[test]
    fn a_project_gets_no_rule_about_a_tool_it_does_not_have() {
        for role in [Role::ProjectLead, Role::ProjectChat] {
            for &kind in AgentKind::ALL {
                let sections = for_role(role, kind, "Studio");
                let text: String = sections.iter().map(|part| part.text.as_str()).collect();
                assert!(text.contains("this computer: \"Studio\""));
                for tool in ToolName::ALL {
                    let watched = matches!(
                        tool,
                        ToolName::WatchPullRequest | ToolName::UnwatchPullRequest
                    );
                    assert!(
                        role.may_use(*tool) || watched || !text.contains(tool.as_str()),
                        "{role} {tool}"
                    );
                }
            }
        }
    }

    #[test]
    fn every_section_fits_a_codex_additional_context_entry() {
        for kind in [AgentKind::Claude, AgentKind::Codex] {
            for section in for_agent(kind) {
                assert!(section.text.len() < 4000, "{}", section.key);
            }
        }
    }

    #[test]
    fn only_claude_learns_send_to_user_and_every_agent_learns_request_secret() {
        let text = |kind| {
            for_agent(kind)
                .into_iter()
                .map(|section| section.text)
                .collect::<Vec<_>>()
                .join("\n\n")
        };
        assert!(text(AgentKind::Claude).contains("send it with `send_to_user`"));
        assert!(!text(AgentKind::Codex).contains("send_to_user"));
        for kind in [AgentKind::Claude, AgentKind::Codex, AgentKind::Acp] {
            assert!(text(kind).contains("call `request_secret`, not a chat ask"));
            assert!(!text(kind).contains("schedule_task"));
            assert!(text(kind).contains("inline HTML to `html_render`"));
            assert!(!text(kind).contains("html_preview"));
            assert!(!text(kind).contains("preview_"));
        }
    }
}
