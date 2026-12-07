use std::path::{Component, Path, PathBuf};

use s1_protocol::{ErrorCode, RpcError};

use crate::git::process::GitCommand;

use super::WorkspaceError;

pub(crate) fn settings_path(path: &str) -> Result<Option<String>, RpcError> {
    let field =
        || RpcError::new(ErrorCode::InvalidParams).with("field", "worktree_sparse_patterns_path");
    let path = path.trim();
    if path.is_empty() {
        return Ok(None);
    }
    if path.chars().any(char::is_control) {
        return Err(field());
    }
    let mut relative = PathBuf::new();
    for part in Path::new(path).components() {
        match part {
            Component::Normal(name) => relative.push(name),
            Component::CurDir => {}
            Component::ParentDir | Component::RootDir | Component::Prefix(_) => return Err(field()),
        }
    }
    if relative.as_os_str().is_empty() {
        return Err(field());
    }
    Ok(Some(relative.to_string_lossy().into_owned()))
}

pub(super) async fn read_patterns(
    repository: &Path,
    oid: &str,
    path: Option<&str>,
) -> Result<Option<Vec<u8>>, WorkspaceError> {
    let Some(path) = path else {
        return Ok(None);
    };
    let output = GitCommand::new(repository)
        .args(["cat-file", "blob", &format!("{oid}:{path}")])
        .without_credential_prompts()
        .allow_non_zero_exit()
        .run()
        .await
        .map_err(|error| WorkspaceError::Create(crate::git::repo::GitError::Process(error)))?;
    if !output.success() || output.stdout_truncated {
        return Err(WorkspaceError::SparsePatternsUnavailable(path.to_owned()));
    }
    Ok(Some(output.stdout))
}
