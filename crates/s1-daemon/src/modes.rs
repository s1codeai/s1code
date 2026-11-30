use s1_protocol::permission::PermissionMode;

const APPROVAL: &[&str] = &["default", "read-only", "manual", "ask"];
const ACCEPT_EDITS: &[&str] = &[
    "acceptEdits",
    "workspace-write",
    "auto-edit",
    "accept-edits",
];
const FULL_ACCESS: &[&str] = &[
    "bypassPermissions",
    "agent-full-access",
    "full-access",
    "yolo",
];

pub fn mode_id(mode: PermissionMode, available: &[String]) -> Option<String> {
    let candidates = match mode {
        PermissionMode::ApprovalRequired => APPROVAL,
        PermissionMode::AutoAcceptEdits => ACCEPT_EDITS,
        PermissionMode::FullAccess => FULL_ACCESS,
    };
    candidates
        .iter()
        .find(|c| available.iter().any(|a| a == *c))
        .map(|c| (*c).to_owned())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn ids(list: &[&str]) -> Vec<String> {
        list.iter().map(|s| (*s).to_owned()).collect()
    }

    #[test]
    fn maps_claude_and_codex_modes() {
        let claude = ids(&[
            "auto",
            "default",
            "acceptEdits",
            "plan",
            "bypassPermissions",
        ]);
        let codex = ids(&["read-only", "agent", "workspace-write", "agent-full-access"]);
        let table = [
            (PermissionMode::ApprovalRequired, "default", "read-only"),
            (
                PermissionMode::AutoAcceptEdits,
                "acceptEdits",
                "workspace-write",
            ),
            (
                PermissionMode::FullAccess,
                "bypassPermissions",
                "agent-full-access",
            ),
        ];
        for (mode, c, x) in table {
            assert_eq!(mode_id(mode, &claude).as_deref(), Some(c));
            assert_eq!(mode_id(mode, &codex).as_deref(), Some(x));
        }
        assert_eq!(mode_id(PermissionMode::FullAccess, &ids(&["only"])), None);
    }
}
