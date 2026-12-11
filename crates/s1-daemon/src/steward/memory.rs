use std::io::{self, Write};
use std::path::{Path, PathBuf};

use s1_protocol::ids::ProjectId;
use s1_protocol::steward::{StewardMemoryFiles, StewardMemoryTarget};
use s1_protocol::{ErrorCode, RpcError};
use s1_provider::Instruction;

use crate::atomic_file::write_atomic;

pub(crate) const SOUL_MAX_LINES: usize = 80;
pub(crate) const MEMORY_MAX_LINES: usize = 120;
const SECTION_MAX_BYTES: usize = 3_800;
const USER_DIRECTIVES_START: &str = "<!-- s1:user-directives:start -->";
const USER_DIRECTIVES_END: &str = "<!-- s1:user-directives:end -->";

pub(crate) const DEFAULT_SOUL: &str = "\
# Project Steward

- Role: Keep this repository healthy, low-noise, and ready for contributors.
- Tone: Concise, factual, action-oriented. Never invent checks or file states.
- Boundaries:
  - Never modify user code directly inside the main checkout; dispatch isolated worktree threads for code changes.
  - Prefer safe deterministic cleanup (merged branches, stale worktrees, build caches) over destructive actions.
  - Respect dismissed and snoozed proposals recorded in memory.
";

pub(crate) const DEFAULT_MEMORY: &str = "\
# Steward Memory
";

fn validate_project_id(project_id: &ProjectId) -> Result<&str, RpcError> {
    let raw = project_id.as_str();
    if raw.is_empty() || raw.contains('/') || raw.contains('\\') || raw.contains("..") {
        return Err(RpcError::new(ErrorCode::InvalidParams).with("field", "project_id"));
    }
    Ok(raw)
}

pub(crate) fn steward_dir(home: &Path, project_id: &ProjectId) -> Result<PathBuf, RpcError> {
    let id = validate_project_id(project_id)?;
    if home.as_os_str().is_empty() {
        return Err(RpcError::internal("daemon home is not configured"));
    }
    Ok(home.join("stewards").join(id))
}

fn read_or_default(path: &Path, default_content: &str) -> Result<String, RpcError> {
    match std::fs::read_to_string(path) {
        Ok(text) => Ok(text),
        Err(error) if error.kind() == io::ErrorKind::NotFound => Ok(default_content.to_owned()),
        Err(error) => Err(RpcError::internal(error)),
    }
}

fn write_text_atomic(path: &Path, content: &str) -> Result<(), RpcError> {
    if let Some(parent) = path.parent() {
        std::fs::create_dir_all(parent).map_err(RpcError::internal)?;
    }
    write_atomic(path, |file| {
        file.write_all(content.as_bytes())?;
        file.sync_all()
    })
    .map_err(RpcError::internal)
}

pub(crate) fn ensure_memory_files(
    home: &Path,
    project_id: &ProjectId,
) -> Result<StewardMemoryFiles, RpcError> {
    if home.as_os_str().is_empty() {
        return Ok(StewardMemoryFiles {
            soul: DEFAULT_SOUL.to_owned(),
            memory: DEFAULT_MEMORY.to_owned(),
        });
    }
    let dir = steward_dir(home, project_id)?;
    std::fs::create_dir_all(&dir).map_err(RpcError::internal)?;
    let soul_path = dir.join("SOUL.md");
    let memory_path = dir.join("MEMORY.md");
    if !soul_path.exists() {
        write_text_atomic(&soul_path, DEFAULT_SOUL)?;
    }
    if !memory_path.exists() {
        write_text_atomic(&memory_path, DEFAULT_MEMORY)?;
    }
    read_memory_files(home, project_id)
}

pub(crate) fn read_memory_files(
    home: &Path,
    project_id: &ProjectId,
) -> Result<StewardMemoryFiles, RpcError> {
    if home.as_os_str().is_empty() {
        return Ok(StewardMemoryFiles {
            soul: DEFAULT_SOUL.to_owned(),
            memory: DEFAULT_MEMORY.to_owned(),
        });
    }
    let dir = steward_dir(home, project_id)?;
    Ok(StewardMemoryFiles {
        soul: read_or_default(&dir.join("SOUL.md"), DEFAULT_SOUL)?,
        memory: read_or_default(&dir.join("MEMORY.md"), DEFAULT_MEMORY)?,
    })
}

pub(crate) fn write_memory_file(
    home: &Path,
    project_id: &ProjectId,
    target: StewardMemoryTarget,
    content: &str,
) -> Result<StewardMemoryFiles, RpcError> {
    let dir = steward_dir(home, project_id)?;
    let file_name = match target {
        StewardMemoryTarget::Soul => "SOUL.md",
        StewardMemoryTarget::Memory => "MEMORY.md",
    };
    write_text_atomic(&dir.join(file_name), content)?;
    read_memory_files(home, project_id)
}

fn format_user_directives_block(
    raw_instruction: Option<&str>,
    directives: &[String],
) -> Option<String> {
    let clean_instruction = raw_instruction
        .map(str::trim)
        .filter(|text| !text.is_empty())
        .map(|text| text.replace(['\r', '\n'], " "));
    let mut clean_directives = Vec::new();
    for entry in directives {
        let trimmed = entry
            .trim()
            .trim_start_matches(['-', '*', '•'])
            .trim()
            .replace(['\r', '\n'], " ");
        if trimmed.is_empty() {
            continue;
        }
        if clean_instruction.as_deref() == Some(trimmed.as_str()) {
            continue;
        }
        if !clean_directives.contains(&trimmed) {
            clean_directives.push(trimmed);
        }
    }
    if clean_instruction.is_none() && clean_directives.is_empty() {
        return None;
    }
    let mut lines = vec![
        USER_DIRECTIVES_START.to_owned(),
        "## User Directives".to_owned(),
        String::new(),
    ];
    if let Some(instruction) = clean_instruction {
        lines.push(format!("- Instruction: {instruction}"));
    }
    for directive in clean_directives {
        lines.push(format!("- {directive}"));
    }
    lines.push(USER_DIRECTIVES_END.to_owned());
    Some(lines.join("\n"))
}

pub(crate) fn merge_soul_directives(
    existing_soul: &str,
    raw_instruction: Option<&str>,
    directives: &[String],
) -> String {
    let block = format_user_directives_block(raw_instruction, directives);
    let (before, after) = match (
        existing_soul.find(USER_DIRECTIVES_START),
        existing_soul.find(USER_DIRECTIVES_END),
    ) {
        (Some(start), Some(end)) if start <= end => (
            existing_soul[..start].trim_end(),
            existing_soul[end + USER_DIRECTIVES_END.len()..].trim_start(),
        ),
        _ => (existing_soul.trim_end(), ""),
    };
    let mut parts = Vec::new();
    if !before.is_empty() {
        parts.push(before.to_owned());
    }
    if let Some(block) = block {
        parts.push(block);
    }
    if !after.is_empty() {
        parts.push(after.trim_end().to_owned());
    }
    if parts.is_empty() {
        String::new()
    } else {
        format!("{}\n", parts.join("\n\n"))
    }
}

pub(crate) fn append_memory_note(
    home: &Path,
    project_id: &ProjectId,
    note: &str,
) -> Result<(), RpcError> {
    if home.as_os_str().is_empty() {
        return Ok(());
    }
    let clean = note.trim();
    if clean.is_empty() {
        return Ok(());
    }
    let files = ensure_memory_files(home, project_id)?;
    let mut updated = files.memory.trim_end().to_owned();
    if !updated.is_empty() {
        updated.push('\n');
    }
    updated.push_str("- ");
    updated.push_str(&clean.replace(['\r', '\n'], " "));
    updated.push('\n');
    let dir = steward_dir(home, project_id)?;
    write_text_atomic(&dir.join("MEMORY.md"), &updated)
}

fn truncate_bounded(text: &str, max_lines: usize, max_bytes: usize) -> String {
    let mut out = String::new();
    for (index, line) in text.lines().take(max_lines).enumerate() {
        let addition = if index == 0 {
            line.len()
        } else {
            line.len() + 1
        };
        if out.len().saturating_add(addition) > max_bytes {
            break;
        }
        if index > 0 {
            out.push('\n');
        }
        out.push_str(line);
    }
    out
}

pub(crate) fn format_steward_instructions(soul: &str, memory: &str) -> Vec<Instruction> {
    let soul_body = truncate_bounded(soul.trim(), SOUL_MAX_LINES, SECTION_MAX_BYTES);
    let memory_body = truncate_bounded(memory.trim(), MEMORY_MAX_LINES, SECTION_MAX_BYTES);
    let mut instructions = Vec::new();
    if !soul_body.is_empty() {
        instructions.push(Instruction {
            key: "steward_soul".into(),
            text: format!("<steward_soul>\n{soul_body}\n</steward_soul>"),
        });
    }
    if !memory_body.is_empty() {
        instructions.push(Instruction {
            key: "steward_memory".into(),
            text: format!("<steward_memory>\n{memory_body}\n</steward_memory>"),
        });
    }
    instructions
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn instructions_enforce_line_caps_and_fences() {
        let long_soul = (1..=120)
            .map(|i| format!("soul line {i}"))
            .collect::<Vec<_>>()
            .join("\n");
        let long_memory = (1..=200)
            .map(|i| format!("memory line {i}"))
            .collect::<Vec<_>>()
            .join("\n");
        let sections = format_steward_instructions(&long_soul, &long_memory);
        assert_eq!(sections.len(), 2);
        assert!(sections[0].text.starts_with("<steward_soul>\n"));
        assert!(sections[0].text.ends_with("\n</steward_soul>"));
        assert!(sections[0].text.lines().count() <= SOUL_MAX_LINES + 2);
        assert!(sections[1].text.starts_with("<steward_memory>\n"));
        assert!(sections[1].text.ends_with("\n</steward_memory>"));
        assert!(sections[1].text.lines().count() <= MEMORY_MAX_LINES + 2);
    }

    #[test]
    fn merge_soul_directives_is_idempotent_and_preserves_manual_sections() {
        let initial =
            format!("{DEFAULT_SOUL}\n## Custom Team Notes\n- Always mention PR numbers.\n");
        let first = merge_soul_directives(
            &initial,
            Some("每天 18:00 汇报，空闲 45 分钟提醒"),
            &["每天 18:00 汇报".into(), "空闲 45 分钟提醒".into()],
        );
        assert!(first.contains("# Project Steward"));
        assert!(first.contains("## Custom Team Notes"));
        assert!(first.contains("- Always mention PR numbers."));
        assert!(first.contains(USER_DIRECTIVES_START));
        assert!(first.contains("- Instruction: 每天 18:00 汇报，空闲 45 分钟提醒"));
        assert!(first.contains("- 每天 18:00 汇报"));
        assert!(first.contains("- 空闲 45 分钟提醒"));

        let second = merge_soul_directives(&first, Some("Silent only"), &["Silent only".into()]);
        assert_eq!(second.matches(USER_DIRECTIVES_START).count(), 1);
        assert_eq!(second.matches(USER_DIRECTIVES_END).count(), 1);
        assert!(!second.contains("每天 18:00 汇报"));
        assert!(second.contains("- Instruction: Silent only"));
        assert!(second.contains("## Custom Team Notes"));

        let idempotent =
            merge_soul_directives(&second, Some("Silent only"), &["Silent only".into()]);
        assert_eq!(second, idempotent);

        let cleared = merge_soul_directives(&second, None, &[]);
        assert!(!cleared.contains(USER_DIRECTIVES_START));
        assert!(!cleared.contains(USER_DIRECTIVES_END));
        assert_eq!(cleared, initial);
    }
}
