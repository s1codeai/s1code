use std::path::{Path, PathBuf};

use s1_protocol::permission::PermissionMode;

pub const APPROVAL_PREFIX: &str = "S1_APPROVAL:";

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Purpose {
    Session,
    Probe,
}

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

const CONTROLLED_ARGS: &[&str] = &[
    "--continue",
    "-c",
    "--export",
    "--fork",
    "--help",
    "-h",
    "--list-models",
    "--mode",
    "--no-session",
    "--print",
    "-p",
    "--resume",
    "-r",
    "--session",
    "--session-id",
    "--version",
    "-v",
];

const VALUE_ARGS: &[&str] = &[
    "--api-key",
    "--append-system-prompt",
    "--exclude-tools",
    "-xt",
    "--extension",
    "-e",
    "--model",
    "--models",
    "--name",
    "-n",
    "--prompt-template",
    "--provider",
    "--session-dir",
    "--skill",
    "--system-prompt",
    "--theme",
    "--thinking",
    "--tools",
    "-t",
    "--tui-mode",
    "--use-theme",
];

const FLAG_ARGS: &[&str] = &[
    "--approve",
    "-a",
    "--no-approve",
    "-na",
    "--no-builtin-tools",
    "-nbt",
    "--no-context-files",
    "-nc",
    "--no-extensions",
    "-ne",
    "--no-mcp",
    "--no-prompt-templates",
    "-np",
    "--no-skills",
    "-ns",
    "--no-themes",
    "--no-tools",
    "-nt",
    "--offline",
    "--verbose",
];

pub(crate) fn args(args: &[String], purpose: Purpose) -> Result<Vec<&str>, &'static str> {
    let mut resolved = Vec::new();
    let mut args = args.iter().map(String::as_str).peekable();
    let mut has_provider = false;
    let mut has_model = false;
    while let Some(arg) = args.next() {
        let (name, value) = arg
            .split_once('=')
            .map_or((arg, None), |(name, value)| (name, Some(value)));
        if CONTROLLED_ARGS.contains(&name) {
            return Err("Pi launch arguments override the managed RPC session");
        }
        if VALUE_ARGS.contains(&name) {
            let value = value
                .or_else(|| args.next())
                .ok_or("Pi launch argument requires a value")?;
            has_provider |= name == "--provider";
            has_model |= name == "--model";
            if purpose == Purpose::Session || !matches!(name, "--extension" | "-e") {
                resolved.extend([name, value]);
            }
        } else if FLAG_ARGS.contains(&arg) {
            resolved.push(arg);
        } else if arg.starts_with("--") && arg.len() > 2 {
            resolved.push(arg);
            if value.is_none()
                && let Some(value) = args.next_if(|arg| !arg.starts_with(['-', '@']))
            {
                resolved.push(value);
            }
        } else {
            return Err("Pi RPC launch arguments cannot include prompts or unknown short flags");
        }
    }
    if has_provider && !has_model {
        return Err("Pi launch argument --provider requires --model");
    }
    Ok(resolved)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn normalizes_model_flags_and_removes_explicit_extensions_for_probes() {
        let input = [
            "--provider=proxy",
            "--model=org/model",
            "--extension=hook.ts",
        ]
        .map(str::to_owned);
        assert_eq!(
            args(&input, Purpose::Session).unwrap(),
            [
                "--provider",
                "proxy",
                "--model",
                "org/model",
                "--extension",
                "hook.ts"
            ],
        );
        assert_eq!(
            args(&input, Purpose::Probe).unwrap(),
            ["--provider", "proxy", "--model", "org/model"],
        );
        assert!(args(&["--session=saved.jsonl".into()], Purpose::Probe).is_err());
    }
}
