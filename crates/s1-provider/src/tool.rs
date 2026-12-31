use s1_protocol::item::{ActionCode, ItemBody};
use s1_protocol::shell::effective_words;
use serde_json::Value;

use crate::output::from_text;

pub fn shell_action(command: &str) -> ActionCode {
    let Some(words) = effective_words(command) else {
        return ActionCode::Execute;
    };
    let Some(first) = words.first().map(String::as_str) else {
        return ActionCode::Execute;
    };
    match first {
        "cat" | "head" | "tail" | "less" | "more" | "bat" | "sed" | "awk" => ActionCode::Read,
        "rg" | "grep" | "ag" | "fd" | "find" => ActionCode::Search,
        "ls" | "tree" | "pwd" | "wc" => ActionCode::List,
        "rm" | "rmdir" | "unlink" => ActionCode::Delete,
        "mv" => ActionCode::Move,
        _ => ActionCode::Execute,
    }
}

#[derive(Clone, Copy, Debug)]
pub enum ToolOutput<'a> {
    Pending,
    Succeeded(&'a Value),
    Failed(&'a Value),
}

impl<'a> ToolOutput<'a> {
    pub fn value(self) -> Option<&'a Value> {
        match self {
            Self::Pending => None,
            Self::Succeeded(value) | Self::Failed(value) => Some(value),
        }
    }

    pub fn exit_code(self) -> Option<i32> {
        match self {
            Self::Pending => None,
            Self::Succeeded(_) => Some(0),
            Self::Failed(_) => Some(1),
        }
    }
}

pub struct ShellCall<'a> {
    pub command: &'a str,
    pub cwd: Option<&'a str>,
}

pub struct ToolCall<'a> {
    pub name: &'a str,
    pub action: ActionCode,
    pub shell: Option<ShellCall<'a>>,
    pub target: Option<&'a str>,
    pub exit_code: Option<i32>,
    pub output: Option<String>,
}

pub fn tool_body(call: ToolCall<'_>) -> ItemBody {
    if let Some(shell) = call.shell {
        return ItemBody::ExecCommand {
            command: shell.command.to_owned(),
            cwd: shell.cwd.map(str::to_owned),
            exit_code: call.exit_code,
            duration_ms: None,
            output: call.output.map(|text| from_text(&text)).unwrap_or_default(),
        };
    }
    ItemBody::Generic {
        viewed_image_path: ItemBody::viewed_image(call.action, call.target),
        action: call.action,
        tool: call.name.to_owned(),
        target: call.target.map(str::to_owned),
        result: call.output.map(Value::String),
    }
}
