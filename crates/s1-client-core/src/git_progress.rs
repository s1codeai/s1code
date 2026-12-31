use std::collections::VecDeque;

use s1_protocol::git_action::{
    GitActionProgressEvent, GitActionProgressKind, GitActionProgressLabel,
};

pub(crate) const RECENT_ACTIONS: usize = 4;
const OUTPUT_LINES: usize = 32;
const RECENT_HOOKS: usize = 8;

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct GitHookState {
    pub name: String,
    pub running: bool,
    pub exit_code: Option<i32>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct GitActionProgressState {
    pub action_id: String,
    pub label: Option<GitActionProgressLabel>,
    pub lines: VecDeque<String>,
    pub hooks: VecDeque<GitHookState>,
    pub running: bool,
}

impl GitActionProgressState {
    pub(crate) fn apply(actions: &mut VecDeque<Self>, event: GitActionProgressEvent) {
        let action =
            if let Some(index) = actions.iter().position(|a| a.action_id == event.action_id) {
                &mut actions[index]
            } else {
                push_bounded(
                    actions,
                    RECENT_ACTIONS,
                    Self {
                        action_id: event.action_id,
                        label: None,
                        lines: VecDeque::new(),
                        hooks: VecDeque::new(),
                        running: true,
                    },
                );
                let Some(action) = actions.back_mut() else {
                    return;
                };
                action
            };
        match event.progress {
            GitActionProgressKind::ActionStarted { .. } => {
                action.lines.clear();
                action.hooks.clear();
                action.label = None;
                action.running = true;
            }
            GitActionProgressKind::PhaseStarted { label, .. } => action.label = Some(label),
            GitActionProgressKind::HookStarted { hook_name } => push_bounded(
                &mut action.hooks,
                RECENT_HOOKS,
                GitHookState {
                    name: hook_name,
                    running: true,
                    exit_code: None,
                },
            ),
            GitActionProgressKind::HookOutput { text, .. } => {
                push_bounded(&mut action.lines, OUTPUT_LINES, text);
            }
            GitActionProgressKind::HookFinished {
                hook_name,
                exit_code,
                ..
            } => {
                if let Some(hook) = action
                    .hooks
                    .iter_mut()
                    .rev()
                    .find(|h| h.name == hook_name && h.running)
                {
                    hook.running = false;
                    hook.exit_code = exit_code;
                } else {
                    push_bounded(
                        &mut action.hooks,
                        RECENT_HOOKS,
                        GitHookState {
                            name: hook_name,
                            running: false,
                            exit_code,
                        },
                    );
                }
            }
            GitActionProgressKind::ActionFinished { .. }
            | GitActionProgressKind::ActionFailed { .. } => {
                action.running = false;
                for hook in &mut action.hooks {
                    hook.running = false;
                }
            }
        }
    }
}

fn push_bounded<T>(items: &mut VecDeque<T>, max: usize, item: T) {
    if items.len() == max {
        items.pop_front();
    }
    items.push_back(item);
}
