use s1_provider::canonicalize_async;

use std::io::ErrorKind;
use std::path::{Path, PathBuf};

use s1_protocol::model::ProjectTrackedFolder;
use s1_protocol::ops::{ProjectCreateNewParams, ProjectCreateNewResult};
use s1_protocol::{ErrorCode, RpcError};
use tokio::io::AsyncWriteExt;
use unicode_normalization::{UnicodeNormalization, char::is_combining_mark};

use super::{Engine, projects::validate_tracked_folders};

const ICON_COLORS: [&str; 15] = [
    "#dc2626", "#ea580c", "#d97706", "#16a34a", "#059669", "#0d9488", "#0891b2", "#0284c7",
    "#2563eb", "#4f46e5", "#7c3aed", "#9333ea", "#c026d3", "#db2777", "#e11d48",
];

impl Engine {
    pub(crate) async fn create_named_project(
        &self,
        params: ProjectCreateNewParams,
    ) -> Result<ProjectCreateNewResult, RpcError> {
        let name = params.name.trim();
        if name.is_empty() || name.chars().count() > 200 || name.chars().any(char::is_control) {
            return Err(RpcError::new(ErrorCode::InvalidParams).with("field", "name"));
        }
        let (root, claimed) = if let Some(path) = params.path.as_deref() {
            (explicit_destination(path).await?, false)
        } else {
            let setting = self.settings().add_project_base_directory;
            let home = std::env::home_dir();
            let base = project_base_directory(&setting, home.as_deref())?;
            (claim_folder(&base, &folder_name(name)).await?, true)
        };
        let root_path = root.to_string_lossy().into_owned();
        let _checkout = self.checkout_lock(&root).lock_owned().await;
        if self.store().project_at(&root_path)?.is_some() {
            return Err(destination_not_empty());
        }
        let created = claimed || claim_explicit_folder(&root).await?;
        let identity = tokio::fs::symlink_metadata(&root)
            .await
            .map_err(RpcError::internal)?;
        let result = self
            .prepare_named_project(&root, &root_path, name, params.tracked_folders)
            .await;
        if result.is_err()
            && created
            && self
                .store()
                .project_at(&root_path)
                .is_ok_and(|owner| owner.is_none())
            && tokio::fs::symlink_metadata(&root)
                .await
                .is_ok_and(|current| same_directory(&current, &identity))
            && let Err(error) = tokio::fs::remove_dir_all(&root).await
        {
            tracing::warn!(%error, "could not remove an incomplete new project");
        }
        result
    }

    async fn prepare_named_project(
        &self,
        root: &Path,
        path: &str,
        name: &str,
        tracked_folders: Vec<ProjectTrackedFolder>,
    ) -> Result<ProjectCreateNewResult, RpcError> {
        let tracked_folders = validate_tracked_folders(path, tracked_folders)?;
        let git = self.git_at(root);
        git.initialize_project().await?;
        tokio::fs::create_dir(root.join("assets"))
            .await
            .map_err(RpcError::internal)?;
        let readme = format!(
            "<img src=\"assets/icon.svg\" width=\"64\" height=\"64\" alt=\"\">\n\n# {name}\n\nCreated in s1code.\n"
        );
        write_scaffold_file(&root.join("README.md"), &readme).await?;
        write_scaffold_file(&root.join("assets/icon.svg"), &icon_svg(name)).await?;
        let commit_error = git.commit_project_scaffold().await?;
        let project = self
            .create_workspace_project(path.to_owned(), name, None, tracked_folders, None)
            .await?;
        Ok(ProjectCreateNewResult {
            project_id: project.project_id,
            workspace_root: project.workspace_root,
            commit_error,
        })
    }
}

fn project_base_directory(setting: &str, home: Option<&Path>) -> Result<PathBuf, RpcError> {
    let setting = setting.trim();
    #[cfg(windows)]
    let normalized = setting.replace('\\', "/");
    #[cfg(windows)]
    let setting = normalized.as_str();
    let path = s1_provider::expand_home_in(setting, home.map(Path::as_os_str));
    if path.is_absolute() {
        return Ok(path);
    }
    if ["./", "../"]
        .into_iter()
        .any(|prefix| setting.starts_with(prefix))
    {
        return std::path::absolute(path).map_err(|_| destination_unavailable());
    }
    let home = home.ok_or_else(destination_unavailable)?;
    Ok(home.join(path))
}

async fn explicit_destination(input: &str) -> Result<PathBuf, RpcError> {
    let input = input.trim();
    if input.is_empty() || input.chars().any(char::is_control) {
        return Err(destination_unavailable());
    }
    let home = std::env::home_dir();
    let expanded = s1_provider::expand_home_in(input, home.as_deref().map(Path::as_os_str));
    let path = std::path::absolute(expanded).map_err(|_| destination_unavailable())?;
    let parent = path.parent().ok_or_else(destination_unavailable)?;
    let leaf = path.file_name().ok_or_else(destination_unavailable)?;
    tokio::fs::create_dir_all(parent)
        .await
        .map_err(|_| destination_unavailable())?;
    let parent = canonicalize_async(parent)
        .await
        .map_err(|_| destination_unavailable())?;
    Ok(parent.join(leaf))
}

async fn claim_explicit_folder(path: &Path) -> Result<bool, RpcError> {
    match tokio::fs::create_dir(path).await {
        Ok(()) => return Ok(true),
        Err(error) if error.kind() == ErrorKind::AlreadyExists => {}
        Err(_error) => return Err(destination_unavailable()),
    }
    let metadata = tokio::fs::symlink_metadata(path)
        .await
        .map_err(|_| destination_unavailable())?;
    if !metadata.is_dir() {
        return Err(destination_not_empty());
    }
    let mut entries = tokio::fs::read_dir(path)
        .await
        .map_err(|_| destination_unavailable())?;
    if entries
        .next_entry()
        .await
        .map_err(|_| destination_unavailable())?
        .is_some()
    {
        return Err(destination_not_empty());
    }
    Ok(false)
}

fn destination_unavailable() -> RpcError {
    RpcError::new(ErrorCode::InvalidParams)
        .with("field", "path")
        .with("reason", "project_destination_unavailable")
}

fn destination_not_empty() -> RpcError {
    RpcError::new(ErrorCode::InvalidParams)
        .with("field", "path")
        .with("reason", "clone_destination_not_empty")
}

fn same_directory(current: &std::fs::Metadata, identity: &std::fs::Metadata) -> bool {
    #[cfg(unix)]
    {
        use std::os::unix::fs::MetadataExt;
        current.dev() == identity.dev() && current.ino() == identity.ino()
    }
    #[cfg(not(unix))]
    {
        !current.file_type().is_symlink()
            && current.is_dir()
            && current.created().ok() == identity.created().ok()
    }
}

async fn write_scaffold_file(path: &Path, text: &str) -> Result<(), RpcError> {
    let mut file = tokio::fs::File::create_new(path)
        .await
        .map_err(RpcError::internal)?;
    file.write_all(text.as_bytes())
        .await
        .map_err(RpcError::internal)?;
    file.flush().await.map_err(RpcError::internal)
}

async fn claim_folder(base: &Path, stem: &str) -> Result<PathBuf, RpcError> {
    tokio::fs::create_dir_all(base)
        .await
        .map_err(|_| destination_unavailable())?;
    let base = canonicalize_async(base)
        .await
        .map_err(|_| destination_unavailable())?;
    for attempt in 1..=100 {
        let folder = base.join(if attempt == 1 {
            stem.to_owned()
        } else {
            format!("{stem}-{attempt}")
        });
        match tokio::fs::create_dir(&folder).await {
            Ok(()) => return Ok(folder),
            Err(error) if error.kind() == ErrorKind::AlreadyExists => continue,
            Err(_error) => return Err(destination_unavailable()),
        }
    }
    Err(RpcError::new(ErrorCode::AlreadyExists).with("reason", "project_folder_names_taken"))
}

fn folder_name(name: &str) -> String {
    let folded = name.chars().fold(String::new(), |mut text, letter| {
        match letter {
            'Ŀ' | 'ŀ' | 'Ł' | 'ł' => text.push('l'),
            'Đ' | 'đ' | 'Ð' | 'ð' => text.push('d'),
            'ß' | 'ẞ' => text.push_str("ss"),
            'Ø' | 'ø' => text.push('o'),
            'Æ' | 'æ' => text.push_str("ae"),
            'Œ' | 'œ' => text.push_str("oe"),
            'Þ' | 'þ' => text.push_str("th"),
            'Ħ' | 'ħ' => text.push('h'),
            'ı' => text.push('i'),
            'ĸ' => text.push('q'),
            'Ŋ' | 'ŋ' | 'ŉ' => text.push('n'),
            'Ŧ' | 'ŧ' => text.push('t'),
            letter => text.push(letter),
        }
        text
    });
    let ascii: String = folded.nfkd().filter(|ch| !is_combining_mark(*ch)).collect();
    let slug = ascii
        .split(|ch: char| !ch.is_ascii_alphanumeric())
        .filter(|word| !word.is_empty())
        .collect::<Vec<_>>()
        .join("-")
        .to_ascii_lowercase();
    let slug = slug.get(..64).unwrap_or(&slug).trim_end_matches('-');
    if slug.is_empty() {
        "project".to_owned()
    } else if matches!(slug, "con" | "prn" | "aux" | "nul")
        || ["com", "lpt"].into_iter().any(|prefix| {
            slug.strip_prefix(prefix)
                .is_some_and(|n| matches!(n.as_bytes(), [b'1'..=b'9']))
        })
    {
        format!("{slug}-project")
    } else {
        slug.to_owned()
    }
}

fn icon_svg(name: &str) -> String {
    let mut initials: String = name
        .split(|ch: char| !ch.is_alphanumeric())
        .filter_map(|word| word.chars().next())
        .take(2)
        .flat_map(char::to_uppercase)
        .collect();
    if initials.is_empty() {
        initials.push(name.chars().next().unwrap_or('?'));
    }
    let initials = initials
        .replace('&', "&amp;")
        .replace('<', "&lt;")
        .replace('>', "&gt;")
        .replace('"', "&quot;");
    let hue = name.chars().fold(0u32, |hash, ch| {
        hash.wrapping_mul(31).wrapping_add(u32::from(ch))
    });
    let background = ICON_COLORS[hue as usize % ICON_COLORS.len()];
    let size = if initials.chars().count() > 1 { 26 } else { 32 };
    format!(
        "<svg xmlns=\"http://www.w3.org/2000/svg\" viewBox=\"0 0 64 64\">\n  <rect width=\"64\" height=\"64\" rx=\"14\" fill=\"{background}\"/>\n  <text x=\"32\" y=\"32\" dy=\"0.35em\" text-anchor=\"middle\" font-family=\"ui-sans-serif, system-ui, -apple-system, sans-serif\" font-size=\"{size}\" font-weight=\"600\" fill=\"#ffffff\">{initials}</text>\n</svg>\n"
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn project_base_accepts_home_relative_and_absolute_settings() {
        let temp = tempfile::tempdir().unwrap();
        let home = temp.path();
        for setting in ["Repos", "~/Repos", home.join("Repos").to_str().unwrap()] {
            assert_eq!(
                project_base_directory(setting, Some(home)).unwrap(),
                home.join("Repos")
            );
        }
        assert_eq!(project_base_directory("", Some(home)).unwrap(), home);
    }

    #[tokio::test]
    async fn explicit_target_accepts_only_a_new_or_empty_directory() {
        let temp = tempfile::tempdir().unwrap();
        let path = temp.path().join("nested/Exact Path");
        let path = explicit_destination(path.to_str().unwrap()).await.unwrap();
        assert!(claim_explicit_folder(&path).await.unwrap());
        assert!(!claim_explicit_folder(&path).await.unwrap());
        tokio::fs::write(path.join("existing"), "keep")
            .await
            .unwrap();
        let error = claim_explicit_folder(&path).await.unwrap_err();
        assert_eq!(error.params["reason"], "clone_destination_not_empty");
        let error = claim_explicit_folder(&path.join("existing"))
            .await
            .unwrap_err();
        assert_eq!(error.params["reason"], "clone_destination_not_empty");
        assert_eq!(
            tokio::fs::read(path.join("existing")).await.unwrap(),
            b"keep"
        );
    }
}
