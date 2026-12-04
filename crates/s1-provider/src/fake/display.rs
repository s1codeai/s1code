use std::io::Write;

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
                let image = "parser-flow.svg";
                let image_bytes = r##"<svg xmlns="http://www.w3.org/2000/svg" width="360" height="160" viewBox="0 0 360 160"><rect width="360" height="160" rx="16" fill="#e8eefb"/><rect x="22" y="57" width="130" height="46" rx="8" fill="#365cb2"/><rect x="208" y="57" width="130" height="46" rx="8" fill="#365cb2"/><path d="M161 80h37m-7-7 7 7-7 7" fill="none" stroke="#365cb2" stroke-width="3"/><text x="87" y="86" fill="white" text-anchor="middle" font-family="sans-serif" font-size="17">Input</text><text x="273" y="86" fill="white" text-anchor="middle" font-family="sans-serif" font-size="17">Parsed pair</text></svg>"##;
                let path = self.cwd.join(image);
                let written = std::fs::OpenOptions::new()
                    .write(true)
                    .create_new(true)
                    .open(&path)
                    .and_then(|mut file| file.write_all(image_bytes.as_bytes()));
                if written.is_ok() || path.is_file() {
                    let key = self.key("image");
                    self.tool(
                        &key,
                        ItemStatus::Completed,
                        ItemBody::Generic {
                            viewed_image_path: Some(image.into()),
                            action: ActionCode::Read,
                            tool: "view_image".into(),
                            target: Some(image.into()),
                            result: None,
                        },
                        true,
                    );
                }
                let preview_image = json!({"type":"image","mimeType":"image/png","data":"iVBORw0KGgoAAAANSUhEUgAAANwAAABuCAIAAADDOuqoAAABK0lEQVR42u3awQnAIBBFQauym1RpJZZgBzkJnrSHBHSRgVeBzMXPptqGFKrkCQSlBKWglKAUlBKUglKCUoJSUEpQCkoJSkEphUX59il9DkpBKUEpKKEUlIISSkEpKKEUlBKUglKCUlBCKSgFJZSCUlBCKSglKAXlD5T5KToSlFBCCaWghBJKKHny0YESSpOQTEJQCkoJSkEpQSkooRSUghJKQSkooRSUkoMMBxlQQgkllFBCCSWUUApKKKGEUoJSUEpQCkooBaWghFJQCkooBaUEpaCUHGTomtMQKAUllFBCKSihhBJKQWkSkp1SUEIpKCUoBaUEpaCEUlAKSigFpaCEUlBKUApKKAWloJSiBKWglKAUlBKUglKCUlBKUEpQCkoJSkEpQSkopc0td7ByfOSc1dYAAAAASUVORK5CYII="});
                for (tool, action, target, result) in [
                    (
                        "web_fetch",
                        ActionCode::Fetch,
                        "https://example.com/parser",
                        json!({"status":200,"contentType":"text/html","text":"Parser reference"}),
                    ),
                    (
                        "web_search",
                        ActionCode::Search,
                        "parser documentation",
                        json!({"web_results":[
                            {"title":"Parser documentation","url":"https://example.com/parser","snippet":"Convert a source line into a key and value."},
                            {"snippet":"A reference without a title or link."},
                            {"url":"https://example.com/parser/options","snippet":"Options for parsing whitespace."}
                        ]}),
                    ),
                    (
                        "mcp__images__preview",
                        ActionCode::Call,
                        "parser preview",
                        json!({"content":[preview_image.clone()]}),
                    ),
                    (
                        "mcp__images__compare",
                        ActionCode::Call,
                        "parser previews",
                        json!({"content":[preview_image.clone(),preview_image]}),
                    ),
                    (
                        "mcp__docs__lookup",
                        ActionCode::Call,
                        "parser references",
                        json!({"content":[{"type":"text","text":"Two matches"}],"structuredContent":{"results":[{"path":"src/parser.rs","line":4},{"path":"tests/parser.rs","line":9}]}}),
                    ),
                ] {
                    let key = self.key("tool");
                    self.tool(
                        &key,
                        ItemStatus::Completed,
                        ItemBody::Generic {
                            viewed_image_path: None,
                            action,
                            tool: tool.into(),
                            target: Some(target.into()),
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
