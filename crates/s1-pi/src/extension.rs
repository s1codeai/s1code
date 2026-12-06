use std::path::{Path, PathBuf};

use s1_protocol::permission::PermissionMode;

pub const APPROVAL_PREFIX: &str = "S1_APPROVAL:";

pub fn mode_token(mode: PermissionMode) -> &'static str {
    match mode {
        PermissionMode::ApprovalRequired | PermissionMode::Auto => "approval_required",
        PermissionMode::AutoAcceptEdits => "auto_accept_edits",
        PermissionMode::FullAccess => "full_access",
    }
}

pub fn write_bridge(dir: &Path) -> std::io::Result<PathBuf> {
    let path = dir.join("s1-pi-bridge.ts");
    std::fs::write(&path, include_str!("bridge.mjs"))?;
    Ok(path)
}
