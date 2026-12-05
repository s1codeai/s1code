use std::path::{Path, PathBuf};

use s1_protocol::permission::PermissionMode;

pub const APPROVAL_PREFIX: &str = "S1_APPROVAL:";

const EXTENSION_SOURCE: &str = r#"import fs from "node:fs";

const READ_TOOLS = new Set(["read", "grep", "find", "ls"]);
const EDIT_TOOLS = new Set(["edit", "write"]);

function currentMode() {
  const file = process.env.S1_PI_MODE_FILE;
  if (file) {
    try {
      return fs.readFileSync(file, "utf8").trim();
    } catch {}
  }
  return process.env.S1_PI_MODE || "approval_required";
}

export default function (pi) {
  const mcpUrl = process.env.S1_PI_MCP_URL;
  const mcpName = process.env.S1_PI_MCP_NAME || "s1code";
  const mcpAuth = process.env.S1_PI_MCP_AUTH;
  const directList = (process.env.S1_PI_MCP_DIRECT || "")
    .split(",")
    .map((s) => s.trim())
    .filter(Boolean);

  if (mcpUrl && typeof pi.registerMcpServer === "function") {
    const toolExposure = {};
    for (const tool of directList) {
      toolExposure[tool] = "direct";
    }
    const headers = mcpAuth ? { Authorization: mcpAuth } : {};
    pi.registerMcpServer(mcpName, {
      url: mcpUrl,
      headers,
      exposure: "deferred",
      toolExposure,
    });
  }

  const mcpPrefix = `mcp__${mcpName.replace(/[^A-Za-z0-9_]/g, "_")}__`;

  pi.on("tool_call", async (event, ctx) => {
    const mode = currentMode();
    if (mode === "full_access") {
      return {};
    }
    const name = String(event.toolName || "");
    if (READ_TOOLS.has(name) || name.startsWith(mcpPrefix)) {
      return {};
    }
    if (mode === "auto_accept_edits" && EDIT_TOOLS.has(name)) {
      return {};
    }
    if (!ctx.hasUI) {
      return { block: true, reason: "Approval required without UI" };
    }
    const payload = JSON.stringify({
      toolCallId: event.toolCallId || null,
      toolName: name,
      input: event.input || {},
    });
    const choice = await ctx.ui.select(
      `S1_APPROVAL:${payload}`,
      ["allow_once", "allow_session", "deny"],
    );
    if (choice === "allow_once" || choice === "allow_session") {
      return {};
    }
    return { block: true, reason: "Denied by user" };
  });
}
"#;

pub fn mode_token(mode: PermissionMode) -> &'static str {
    match mode {
        PermissionMode::ApprovalRequired | PermissionMode::Auto => "approval_required",
        PermissionMode::AutoAcceptEdits => "auto_accept_edits",
        PermissionMode::FullAccess => "full_access",
    }
}

pub fn write_bridge(dir: &Path, mode: PermissionMode) -> std::io::Result<(PathBuf, PathBuf)> {
    let ext_path = dir.join("s1-pi-bridge.ts");
    let mode_path = dir.join("s1-pi-mode.txt");
    std::fs::write(&ext_path, EXTENSION_SOURCE)?;
    std::fs::write(&mode_path, mode_token(mode))?;
    Ok((ext_path, mode_path))
}

pub fn update_mode(mode_path: &Path, mode: PermissionMode) -> std::io::Result<()> {
    std::fs::write(mode_path, mode_token(mode))
}
