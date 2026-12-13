use s1_provider::canonicalize_async;

use std::io::ErrorKind;
use std::path::{Path, PathBuf};

use s1_protocol::ops::{ProjectCreateNewParams, ProjectCreateNewResult, ProjectCreateParams};
use s1_protocol::{ErrorCode, RpcError};
use tokio::io::AsyncWriteExt;
use unicode_normalization::{UnicodeNormalization, char::is_combining_mark};

use super::Engine;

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
        let base = self.home().join("projects");
        let root = claim_folder(&base, &folder_name(name)).await?;
        let root_path = root.to_string_lossy().into_owned();
        let _checkout = self.checkout_lock(&root).lock_owned().await;
        let identity = tokio::fs::symlink_metadata(&root)
            .await
            .map_err(RpcError::internal)?;
        let result = self.prepare_named_project(&root, &root_path, name).await;
        if result.is_err()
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
    ) -> Result<ProjectCreateNewResult, RpcError> {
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
            .create_project(ProjectCreateParams {
                workspace_root: path.to_owned(),
                name: Some(name.to_owned()),
                default_agent_id: None,
            })
            .await?;
        Ok(ProjectCreateNewResult {
            project_id: project.project_id,
            workspace_root: project.workspace_root,
            commit_error,
        })
    }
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
        .map_err(RpcError::internal)?;
    let base = canonicalize_async(base).await.map_err(RpcError::internal)?;
    for attempt in 1..=100 {
        let folder = base.join(if attempt == 1 {
            stem.to_owned()
        } else {
            format!("{stem}-{attempt}")
        });
        match tokio::fs::create_dir(&folder).await {
            Ok(()) => return Ok(folder),
            Err(error) if error.kind() == ErrorKind::AlreadyExists => continue,
            Err(error) => return Err(RpcError::internal(error)),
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
