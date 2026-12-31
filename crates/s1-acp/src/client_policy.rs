use std::collections::BTreeSet;
use std::io::ErrorKind;
use std::path::{Path, PathBuf};

use s1_protocol::permission::PermissionMode;
use s1_protocol::platform::canonicalize;
use s1_provider::json::str_of;
use serde_json::{Value, json};

use crate::profile::McpCallShape;

const MAX_CHANGED_PATHS: usize = 256;
const RAW_INPUT_PATH_KEYS: [&str; 3] = ["path", "filePath", "file_path"];

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Disposition {
    Allow,
    Ask,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) enum ChangedPaths {
    Known(BTreeSet<String>),
    Unknown,
}

struct Collector {
    paths: BTreeSet<String>,
    complete: bool,
}

impl Default for Collector {
    fn default() -> Self {
        Self {
            paths: BTreeSet::new(),
            complete: true,
        }
    }
}

impl Collector {
    fn require(&mut self, value: &Value) {
        match checkable_path(value) {
            Some(path) => {
                self.paths.insert(path);
            }
            None => self.complete = false,
        }
    }
}

impl ChangedPaths {
    pub fn of_tool_call(tool: &Value) -> Self {
        let mut c = Collector::default();
        match &tool["locations"] {
            Value::Array(locations) => locations
                .iter()
                .for_each(|location| c.require(&location["path"])),
            Value::Null => {}
            _ => c.complete = false,
        }
        match &tool["content"] {
            Value::Array(entries) => {
                for entry in entries {
                    match entry["type"].as_str() {
                        Some("content" | "terminal") => {}
                        Some("diff") => match &entry["changes"] {
                            Value::Null => c.require(&entry["path"]),
                            Value::Array(changes) => {
                                if !entry["path"].is_null() {
                                    c.require(&entry["path"]);
                                }
                                for change in changes {
                                    match change["operation"].as_str() {
                                        Some("move") => {
                                            c.require(&change["oldPath"]);
                                            c.require(&change["path"]);
                                        }
                                        Some("add" | "delete" | "modify" | "copy") => {
                                            c.require(&change["path"])
                                        }
                                        _ => c.complete = false,
                                    }
                                }
                            }
                            _ => c.complete = false,
                        },
                        _ => c.complete = false,
                    }
                }
            }
            Value::Null => {}
            _ => c.complete = false,
        }
        if tool["rawInput"].is_object() {
            for key in RAW_INPUT_PATH_KEYS {
                let value = &tool["rawInput"][key];
                if !value.is_null() {
                    c.require(value);
                }
            }
        }
        if c.complete && c.paths.len() <= MAX_CHANGED_PATHS {
            Self::Known(c.paths)
        } else {
            Self::Unknown
        }
    }

    pub fn merge(self, other: Self) -> Self {
        match (self, other) {
            (Self::Known(mut left), Self::Known(right)) => {
                left.extend(right);
                if left.len() > MAX_CHANGED_PATHS {
                    Self::Unknown
                } else {
                    Self::Known(left)
                }
            }
            _ => Self::Unknown,
        }
    }

    fn stay_within(&self, cwd: &Path, extra_roots: &[PathBuf]) -> bool {
        let Self::Known(paths) = self else {
            return false;
        };
        let roots: Vec<_> = std::iter::once(cwd)
            .chain(extra_roots.iter().map(PathBuf::as_path))
            .filter_map(canonical_for_containment)
            .collect();
        !paths.is_empty()
            && paths.iter().all(|path| {
                canonical_for_containment(&cwd.join(path))
                    .is_some_and(|resolved| roots.iter().any(|root| resolved.starts_with(root)))
            })
    }
}

pub(crate) fn disposition(
    mode: PermissionMode,
    cwd: &Path,
    extra_roots: &[PathBuf],
    kind: Option<&str>,
    changed: &ChangedPaths,
) -> Disposition {
    let kind = kind.unwrap_or("other");
    if matches!(kind, "read" | "search" | "think") {
        return Disposition::Allow;
    }
    match mode {
        PermissionMode::ApprovalRequired => Disposition::Ask,
        PermissionMode::AutoAcceptEdits => {
            if matches!(kind, "edit" | "delete" | "move") && changed.stay_within(cwd, extra_roots) {
                Disposition::Allow
            } else {
                Disposition::Ask
            }
        }
        PermissionMode::Auto | PermissionMode::FullAccess => Disposition::Allow,
    }
}

fn checkable_path(value: &Value) -> Option<String> {
    let text = value.as_str()?;
    if text.trim().is_empty() || text.contains('\0') {
        return None;
    }
    if Path::new(text).is_absolute() {
        return Some(text.to_owned());
    }
    let scheme = text.split_once(':').is_some_and(|(head, _)| {
        head.chars().next().is_some_and(|c| c.is_ascii_alphabetic())
            && head
                .chars()
                .all(|c| c.is_ascii_alphanumeric() || "+.-".contains(c))
    });
    if text.starts_with('~') || scheme || text.contains('\\') {
        return None;
    }
    Some(text.to_owned())
}

fn canonical_for_containment(path: &Path) -> Option<PathBuf> {
    let mut existing = path;
    let mut rest = Vec::new();
    loop {
        match canonicalize(existing) {
            Ok(mut canonical) => {
                canonical.extend(rest.into_iter().rev());
                return Some(canonical);
            }
            Err(error)
                if error.kind() == ErrorKind::NotFound
                    && matches!(existing.symlink_metadata(), Err(error) if error.kind() == ErrorKind::NotFound) =>
            {
                rest.push(existing.file_name()?);
                existing = existing.parent()?;
            }
            Err(_) => return None,
        }
    }
}

pub(crate) struct McpCall<'a> {
    pub server: &'a str,
    pub tool: &'a str,
    pub input: &'a Value,
}

pub(crate) fn mcp_call(shape: McpCallShape, tool: &Value) -> Option<McpCall<'_>> {
    let raw = &tool["rawInput"];
    match shape {
        McpCallShape::CallMcpTool if tool["name"] == "call_mcp_tool" => Some(McpCall {
            server: str_of(raw, "ServerName")?,
            tool: str_of(raw, "ToolName")?,
            input: &raw["Arguments"],
        }),
        McpCallShape::UseTool if tool["_meta"]["x.ai/tool"]["name"] == "use_tool" => {
            let (server, name) = str_of(raw, "tool_name")?.split_once("__")?;
            Some(McpCall {
                server,
                tool: name,
                input: &raw["tool_input"],
            })
        }
        McpCallShape::CallMcpTool | McpCallShape::UseTool => None,
    }
}

pub(crate) fn wrapped_call(tool: &Value) -> Option<McpCall<'_>> {
    [McpCallShape::CallMcpTool, McpCallShape::UseTool]
        .into_iter()
        .find_map(|shape| mcp_call(shape, tool))
}

pub(crate) fn permission_tool(params: &Value, request_id: &Value) -> Value {
    if !params["toolCall"].is_null() {
        return params["toolCall"].clone();
    }
    let subject = &params["subject"];
    if subject["type"] == "tool_call" {
        return subject["toolCall"].clone();
    }
    json!({
        "toolCallId": subject["toolCallId"].as_str().map(str::to_owned).unwrap_or_else(|| request_id.to_string()),
        "title": params["title"],
        "kind": if subject["type"] == "command" { "execute" } else { "other" },
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn known(paths: &[&str]) -> ChangedPaths {
        ChangedPaths::Known(paths.iter().map(|p| (*p).to_owned()).collect())
    }

    #[test]
    fn an_mcp_call_is_known_only_by_the_agents_own_wrapper() {
        let nested = json!({"name": "project_memory", "arguments": {"action": "save"}});
        let agy = json!({"name": "call_mcp_tool", "kind": "execute", "rawInput": {
            "ServerName": "s1code", "ToolName": "tool_call", "Arguments": nested
        }});
        let grok = json!({
            "kind": "other", "title": "s1code__tool_call",
            "_meta": {"x.ai/tool": {"name": "use_tool", "kind": "use_tool"}},
            "rawInput": {
                "variant": "MCPTool", "tool_name": "s1code__tool_call", "tool_input": nested
            }
        });
        for (shape, tool) in [
            (McpCallShape::CallMcpTool, &agy),
            (McpCallShape::UseTool, &grok),
        ] {
            let call = mcp_call(shape, tool).unwrap();
            assert_eq!((call.server, call.tool), ("s1code", "tool_call"));
            assert_eq!(call.input, &nested);
            assert_eq!(wrapped_call(tool).unwrap().input, &nested);
        }
        let mut other = agy;
        other["name"] = json!("another_tool");
        assert!(mcp_call(McpCallShape::CallMcpTool, &other).is_none());
        let mut other = grok;
        other["_meta"]["x.ai/tool"]["name"] = json!("run_terminal_command");
        assert!(mcp_call(McpCallShape::UseTool, &other).is_none());
    }

    #[test]
    fn reads_never_ask_and_approval_required_asks_for_everything_else() {
        let cwd = Path::new("/tmp");
        for mode in [
            PermissionMode::ApprovalRequired,
            PermissionMode::AutoAcceptEdits,
            PermissionMode::Auto,
            PermissionMode::FullAccess,
        ] {
            assert_eq!(
                disposition(mode, cwd, &[], Some("read"), &ChangedPaths::Unknown),
                Disposition::Allow
            );
        }
        assert_eq!(
            disposition(
                PermissionMode::ApprovalRequired,
                cwd,
                &[],
                Some("edit"),
                &known(&["a.txt"])
            ),
            Disposition::Ask
        );
        assert_eq!(
            disposition(
                PermissionMode::ApprovalRequired,
                cwd,
                &[],
                None,
                &known(&[])
            ),
            Disposition::Ask
        );
    }

    #[test]
    fn auto_accept_edits_allows_only_mutations_inside_the_workspace() {
        let dir = tempfile::tempdir().unwrap();
        let cwd = dir.path();
        let mode = PermissionMode::AutoAcceptEdits;
        assert_eq!(
            disposition(mode, cwd, &[], Some("edit"), &known(&["new/dir/a.txt"])),
            Disposition::Allow
        );
        assert_eq!(
            disposition(mode, cwd, &[], Some("edit"), &known(&["../escape.txt"])),
            Disposition::Ask
        );
        assert_eq!(
            disposition(mode, cwd, &[], Some("edit"), &known(&["/etc/hosts"])),
            Disposition::Ask
        );
        assert_eq!(
            disposition(mode, cwd, &[], Some("edit"), &ChangedPaths::Unknown),
            Disposition::Ask
        );
        assert_eq!(
            disposition(mode, cwd, &[], Some("edit"), &known(&[])),
            Disposition::Ask
        );
        assert_eq!(
            disposition(mode, cwd, &[], Some("execute"), &known(&["a.txt"])),
            Disposition::Ask
        );
    }

    #[test]
    fn auto_accept_edits_allows_tracked_roots_and_asks_for_siblings() {
        let temp = tempfile::tempdir().unwrap();
        let cwd = temp.path().join("workspace");
        let root = temp.path().join("shared");
        std::fs::create_dir(&cwd).unwrap();
        std::fs::create_dir(&root).unwrap();
        let roots = [root.clone()];
        for (path, expected) in [
            (root.join("new/file"), Disposition::Allow),
            (temp.path().join("shared-other/file"), Disposition::Ask),
        ] {
            assert_eq!(
                disposition(
                    PermissionMode::AutoAcceptEdits,
                    &cwd,
                    &roots,
                    Some("edit"),
                    &known(&[path.to_str().unwrap()]),
                ),
                expected
            );
        }
    }

    #[test]
    fn auto_and_full_access_allow_everything() {
        for mode in [PermissionMode::Auto, PermissionMode::FullAccess] {
            assert_eq!(
                disposition(
                    mode,
                    Path::new("/tmp"),
                    &[],
                    Some("execute"),
                    &ChangedPaths::Unknown
                ),
                Disposition::Allow
            );
        }
    }

    #[test]
    fn changed_paths_read_locations_diffs_and_raw_input() {
        let tool = json!({
            "locations": [{"path": "/w/a.rs"}],
            "content": [
                {"type": "content", "content": {"type": "text", "text": "x"}},
                {"type": "diff", "path": "/w/b.rs", "oldText": "", "newText": "y"},
                {"type": "diff", "changes": [
                    {"operation": "move", "oldPath": "/w/c.rs", "path": "/w/d.rs"}
                ]}
            ],
            "rawInput": {"file_path": "/w/e.rs"}
        });
        assert_eq!(
            ChangedPaths::of_tool_call(&tool),
            known(&["/w/a.rs", "/w/b.rs", "/w/c.rs", "/w/d.rs", "/w/e.rs"])
        );
    }

    #[test]
    fn unknown_parts_make_changed_paths_unknown() {
        for tool in [
            json!({"locations": [{"line": 3}]}),
            json!({"content": [{"type": "image"}]}),
            json!({"content": [{"type": "diff", "changes": [{"operation": "chmod", "path": "a"}]}]}),
            json!({"rawInput": {"path": "~/secret"}}),
            json!({"rawInput": {"path": "file:///etc/hosts"}}),
            json!({"locations": "nope"}),
        ] {
            assert_eq!(
                ChangedPaths::of_tool_call(&tool),
                ChangedPaths::Unknown,
                "{tool}"
            );
        }
        assert_eq!(
            known(&["a"]).merge(ChangedPaths::Unknown),
            ChangedPaths::Unknown
        );
    }
}
