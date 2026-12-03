use super::*;
use s1_protocol::item::ContextResetReason;
use serde_json::json;

impl Turn<'_> {
    pub(super) async fn display(&mut self, name: &str) -> Result<(), Stop> {
        match name {
            "tools-rich" => {
                self.tools(false, concat!(
                    "**Reviewed all three cases.**\n\n",
                    "Plain and empty values passed. Whitespace around the `=` separator remained in the parsed key.\n\n",
                    "Trim both sides before storing the pair, then rerun the parser tests."
                )).await?;
                let cwd = self.cwd.display().to_string();
                let output = format!(
                    "\x1b[32mPASS\x1b[0m\n{}\nLast assertion failed",
                    "verified sample\n".repeat(3_000)
                );
                self.command(&cwd, "cargo test --color always", &output, 1)
                    .await?;
                self.progress(&["Inspect results", "Review failure"], 1);
                for (tool, action, result) in [
                    (
                        "web_fetch",
                        ActionCode::Fetch,
                        json!({"status":200,"contentType":"text/html","text":"Parser reference"}),
                    ),
                    (
                        "mcp__images__preview",
                        ActionCode::Call,
                        json!({"content":[{"type":"image","mimeType":"image/png","data":"iVBORw0KGgoAAAANSUhEUgAAAAEAAAABCAQAAAC1HAwCAAAAC0lEQVR42mP8/x8AAwMCAO+a/EcAAAAASUVORK5CYII="}]}),
                    ),
                    (
                        "mcp__docs__lookup",
                        ActionCode::Call,
                        json!({"content":[{"type":"text","text":"Two matches"}],"structuredContent":{"results":[{"path":"src/parser.rs","line":4},{"path":"tests/parser.rs","line":9}]}}),
                    ),
                ] {
                    let key = self.key("tool");
                    self.tool(
                        &key,
                        ItemStatus::Completed,
                        ItemBody::Generic {
                            action,
                            tool: tool.into(),
                            target: Some("parser".into()),
                            result: Some(result),
                        },
                        true,
                    );
                }
                self.message("Tool inspection complete. One command failed.")
                    .await
            }
            "render" => {
                let example = format!(
                    "## Render samples\n\n```mermaid\nflowchart LR\n  Input --> Parser --> Output\n```\n\n```html\n<article><h1>Parser report</h1></article>\n```\n\n```html\n<script>void 0</script><img src=\"https://example.invalid/preview.png\">\n```\n\n```text\n{}\n```",
                    "large block\n".repeat(768)
                );
                self.message(&example).await
            }
            "context" => {
                match self.variant {
                    Some("compact") => self.context /= 4,
                    Some("reset") => {
                        self.context = 1_200;
                        let key = self.key("context");
                        self.tool(
                            &key,
                            ItemStatus::Completed,
                            ItemBody::ContextReset {
                                reason: ContextResetReason::UserRequested,
                            },
                            true,
                        );
                    }
                    _ => {}
                }
                self.message(&format!(
                    "Context: {} / {FAKE_CONTEXT_WINDOW} tokens",
                    self.context
                ))
                .await
            }
            _ if self.variant == Some("demo") && self.attachments.is_empty() => {
                self.attachment_demo().await
            }
            _ => {
                let mut lines = vec!["## Received attachments".to_owned()];
                lines.extend(self.attachments.iter().map(|saved| {
                    let a = &saved.attachment;
                    format!("- {} ({}, {} bytes)", a.name, a.mime_type, a.size_bytes)
                }));
                lines.extend(
                    self.prompt
                        .split_whitespace()
                        .filter(|s| s.starts_with('@') || s.starts_with("s1-context://"))
                        .map(|s| format!("- {s}")),
                );
                if lines.len() == 1 {
                    lines.push("No attachments or file mentions.".into());
                }
                self.message(&lines.join("\n")).await
            }
        }
    }
}
