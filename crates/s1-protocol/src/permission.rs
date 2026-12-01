use serde::{Deserialize, Serialize};

use crate::item::ActionCode;
use crate::shell::{effective_words, is_compound, program};

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum PermissionMode {
    ApprovalRequired,
    AutoAcceptEdits,
    Auto,
    FullAccess,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Verdict {
    Allow,
    Ask,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Decision {
    Deny,
    AllowOnce,
    AllowSession,
}

#[derive(Clone, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub struct SessionScope {
    pub key: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub label: Option<String>,
}

impl PermissionMode {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::ApprovalRequired => "approval-required",
            Self::AutoAcceptEdits => "auto-accept-edits",
            Self::Auto => "auto",
            Self::FullAccess => "full-access",
        }
    }

    pub fn parse(value: &str) -> Option<Self> {
        Some(match value {
            "approval-required" => Self::ApprovalRequired,
            "auto-accept-edits" => Self::AutoAcceptEdits,
            "auto" => Self::Auto,
            "full-access" => Self::FullAccess,
            _ => return None,
        })
    }

    pub fn narrow(self, requested: PermissionMode) -> PermissionMode {
        self.min(requested)
    }

    pub fn verdict(self, action: ActionCode) -> Verdict {
        use ActionCode::*;
        let allowed = match self {
            Self::FullAccess => true,
            Self::AutoAcceptEdits => matches!(action, Read | Search | List | Edit | Create | Move),
            Self::ApprovalRequired | Self::Auto => matches!(action, Read | Search | List),
        };
        if allowed {
            Verdict::Allow
        } else {
            Verdict::Ask
        }
    }
}

const DELETE_PROGRAMS: &[&str] = &["rm", "rmdir", "unlink", "shred"];
const NEVER_SESSION_PROGRAMS: &[&str] = &[
    "sudo", "su", "doas", "dd", "mkfs", "eval", "exec", "sh", "bash", "zsh", "fish", "dash",
    "xargs",
];
const RUNNER_SUBCOMMANDS: &[&str] = &["run", "exec", "x", "dlx"];

impl SessionScope {
    pub fn for_request(action: ActionCode, command: Option<&str>) -> Option<SessionScope> {
        match action {
            ActionCode::Delete => None,
            ActionCode::Execute => command.and_then(command_prefix).map(|prefix| SessionScope {
                key: format!("execute:{prefix}"),
                label: Some(prefix),
            }),
            other => Some(SessionScope {
                key: other.as_str().to_owned(),
                label: None,
            }),
        }
    }
}

pub fn command_is_delete(command: &str) -> bool {
    effective_words(command)
        .as_deref()
        .and_then(program)
        .is_some_and(|p| DELETE_PROGRAMS.contains(&p))
}

fn command_prefix(command: &str) -> Option<String> {
    if is_compound(command) {
        return None;
    }
    let words = effective_words(command)?;
    let name = program(&words)?.to_owned();
    if DELETE_PROGRAMS.contains(&name.as_str()) || NEVER_SESSION_PROGRAMS.contains(&name.as_str()) {
        return None;
    }
    let mut prefix = vec![name];
    let mut rest = words[1..].iter();
    if let Some(sub) = rest.next().filter(|w| is_subcommand(w)) {
        prefix.push(sub.clone());
        if RUNNER_SUBCOMMANDS.contains(&sub.as_str())
            && let Some(script) = rest.next().filter(|w| is_subcommand(w))
        {
            prefix.push(script.clone());
        }
    }
    Some(prefix.join(" "))
}

fn is_subcommand(word: &str) -> bool {
    !word.is_empty()
        && !word.starts_with('-')
        && word
            .chars()
            .all(|c| c.is_ascii_alphanumeric() || matches!(c, '-' | '_' | ':'))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn modes_are_ordered_and_narrowing_never_widens() {
        use PermissionMode::*;
        assert!(ApprovalRequired < AutoAcceptEdits && AutoAcceptEdits < FullAccess);
        assert_eq!(AutoAcceptEdits.narrow(FullAccess), AutoAcceptEdits);
        assert_eq!(FullAccess.narrow(ApprovalRequired), ApprovalRequired);
    }

    #[test]
    fn verdict_table_matches_architecture() {
        use ActionCode::*;
        use PermissionMode::*;
        let all = [
            Read, Search, List, Edit, Create, Delete, Move, Execute, Delegate, Fetch, Call,
        ];
        let allowed = |mode: PermissionMode| {
            all.iter()
                .copied()
                .filter(|a| mode.verdict(*a) == Verdict::Allow)
                .collect::<Vec<_>>()
        };
        assert_eq!(allowed(ApprovalRequired), vec![Read, Search, List]);
        assert_eq!(
            allowed(AutoAcceptEdits),
            vec![Read, Search, List, Edit, Create, Move]
        );
        assert_eq!(allowed(Auto), vec![Read, Search, List]);
        assert_eq!(allowed(FullAccess), all.to_vec());
    }

    #[test]
    fn auto_ranks_between_auto_edits_and_full_access_like_t3() {
        use PermissionMode::*;
        assert!(AutoAcceptEdits < Auto && Auto < FullAccess);
        assert_eq!(Auto.narrow(FullAccess), Auto);
        assert_eq!(FullAccess.narrow(Auto), Auto);
        assert_eq!(PermissionMode::parse("auto"), Some(Auto));
        assert_eq!(serde_json::to_value(Auto).unwrap(), "auto");
    }

    #[test]
    fn mode_serializes_kebab_case() {
        let json = serde_json::to_value(PermissionMode::AutoAcceptEdits).unwrap();
        assert_eq!(json, "auto-accept-edits");
        assert_eq!(
            PermissionMode::parse("full-access"),
            Some(PermissionMode::FullAccess)
        );
    }

    fn exec_scope(cmd: &str) -> Option<String> {
        SessionScope::for_request(ActionCode::Execute, Some(cmd)).map(|s| s.key)
    }

    #[test]
    fn execute_scope_is_program_plus_subcommand() {
        assert_eq!(
            exec_scope("cargo test --release").as_deref(),
            Some("execute:cargo test")
        );
        assert_eq!(exec_scope("ls -la").as_deref(), Some("execute:ls"));
        assert_eq!(
            exec_scope("/usr/bin/git status").as_deref(),
            Some("execute:git status")
        );
        assert_eq!(
            exec_scope("RUST_LOG=debug cargo run").as_deref(),
            Some("execute:cargo run")
        );
        assert_eq!(
            exec_scope("npm run build -- --watch").as_deref(),
            Some("execute:npm run build")
        );
        assert_eq!(
            exec_scope("python3 scripts/gen.py").as_deref(),
            Some("execute:python3")
        );
    }

    #[test]
    fn execute_scope_refuses_compound_and_dangerous_commands() {
        for cmd in [
            "cargo test && rm -rf /",
            "cat a | sh",
            "echo $(whoami)",
            "ls > out.txt",
            "sleep 1 &",
            "rm -rf target",
            "sudo cargo test",
            "unterminated 'quote",
            "",
        ] {
            assert_eq!(exec_scope(cmd), None, "{cmd}");
        }
    }

    #[test]
    fn non_execute_scopes_are_category_wide_except_delete() {
        let edit = SessionScope::for_request(ActionCode::Edit, None).unwrap();
        assert_eq!(edit.key, "edit");
        assert_eq!(edit.label, None);
        assert!(SessionScope::for_request(ActionCode::Delete, None).is_none());
    }

    #[test]
    fn scope_label_is_the_prefix() {
        let scope =
            SessionScope::for_request(ActionCode::Execute, Some("cargo test -p x")).unwrap();
        assert_eq!(scope.label.as_deref(), Some("cargo test"));
    }

    #[test]
    fn detects_delete_commands() {
        assert!(command_is_delete("rm -rf target"));
        assert!(command_is_delete("FOO=1 /bin/rm x"));
        assert!(!command_is_delete("cargo test"));
    }

    #[test]
    fn rtk_rewritten_commands_scope_like_the_originals() {
        assert_eq!(
            exec_scope("rtk cargo test -p x").as_deref(),
            Some("execute:cargo test")
        );
        assert_eq!(
            exec_scope("rtk test npm test").as_deref(),
            Some("execute:npm test")
        );
        assert_eq!(exec_scope("rtk read a.rs").as_deref(), Some("execute:cat"));
        assert!(command_is_delete("rtk run rm -rf build"));
        assert_eq!(exec_scope("bash -c 'anything goes'"), None);
        assert_eq!(exec_scope("rtk"), None);
    }
}
