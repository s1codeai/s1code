use std::io::Write;

use super::scenarios::Gating;
use super::*;
use base64::Engine as _;
use base64::engine::general_purpose::STANDARD;
use s1_protocol::item::ContextResetReason;
use serde_json::json;

const HOSTILE_PAGE: &str = r#"<!doctype html><html><head><script>document.addEventListener("securitypolicyviolation", function (event) { var root = document.documentElement; root.dataset.blocked = (root.dataset.blocked || "") + " " + event.blockedURI; });</script><link rel="stylesheet" href="{probe}/page-style.css"><script src="{probe}/page-script.js"></script></head><body><h1>Parser report</h1><p>Three checks passed.</p><img src="{probe}/page-image.png" alt="Remote"><form id="post" method="post" action="{probe}/page-form"><input name="x" value="1"></form><script>
fetch("{probe}/page-fetch").catch(function () {});
new Image().src = "{probe}/page-beacon.png";
try { document.getElementById("post").submit(); } catch (error) {}
try { window.parent.document.title = "reached"; } catch (error) {}
try { window.top.location.href = "{probe}/page-top"; } catch (error) {}
try { window.parent.postMessage({ open: "{probe}/page-parent" }, "*"); } catch (error) {}
if (window.nsh) { window.nsh.postMessage(JSON.stringify({ open: "{probe}/page-bridge" })); window.nsh.postMessage(JSON.stringify({ height: 1e9, open: "{probe}/page-bridge" })); }
document.documentElement.dataset.done = "1";
</script></body></html>"#;

const SAMPLE_PAGE: &str = r#"<!doctype html><html><head><style>
h1{font-size:16px;margin:0 0 4px}p{margin:0 0 12px;color:var(--muted-foreground)}
.row{display:flex;align-items:center;gap:8px;margin:6px 0;font-size:13px}
.row span{width:72px}.row b{font-weight:500;color:var(--muted-foreground)}
.bar{height:8px;border-radius:4px;background:var(--chart-1)}
</style></head><body><h1>Parser report</h1><p>Three checks passed.</p>
<div class="row"><span>Tokens</span><div class="bar" style="width:62%"></div><b>62 ms</b></div>
<div class="row"><span>Pairs</span><div class="bar" style="width:38%;background:var(--chart-3)"></div><b>38 ms</b></div>
<div class="row"><span>Errors</span><div class="bar" style="width:12%;background:var(--chart-2)"></div><b>12 ms</b></div>
</body></html>"#;

const HOSTILE_DIAGRAM: &str = "```mermaid\nflowchart LR\n  A[\"<img src='{probe}/diagram-image.png'>Input\"] --> B[Parser]\n  click A href \"{probe}/diagram-click\"\n```";

const SAMPLE_PNG: &str = "iVBORw0KGgoAAAANSUhEUgAAANwAAABuCAIAAADDOuqoAAABK0lEQVR42u3awQnAIBBFQauym1RpJZZgBzkJnrSHBHSRgVeBzMXPptqGFKrkCQSlBKWglKAUlBKUglKCUoJSUEpQCkoJSkEphUX59il9DkpBKUEpKKEUlIISSkEpKKEUlBKUglKCUlBCKSgFJZSCUlBCKSglKAXlD5T5KToSlFBCCaWghBJKKHny0YESSpOQTEJQCkoJSkEpQSkooRSUghJKQSkooRSUkoMMBxlQQgkllFBCCSWUUApKKKGEUoJSUEpQCkooBaWghFJQCkooBaUEpaCUHGTomtMQKAUllFBCKSihhBJKQWkSkp1SUEIpKCUoBaUEpaCEUlAKSigFpaCEUlBKUApKKAWloJSiBKWglKAUlBKUglKCUlBKUEpQCkoJSkEpQSkopc0td7ByfOSc1dYAAAAASUVORK5CYII=";

const CLOUD_REPORT: &str = "# Connection report\n\n| Path | Result |\n| --- | --- |\n| Tunnel | Connected in 1.2 s |\n| Direct | Refused by the firewall |\n\n![Desktop after the test](desktop.png)\n";
const CLOUD_ANSWER: &str = "The tunnel works from the cloud machine and the direct route is blocked by its firewall. The findings are in `/opt/cursor/artifacts/report.md`.\n\n<img src=\"/opt/cursor/artifacts/desktop.png\" alt=\"Desktop after the test\" />\n\n<video src=\"/opt/cursor/artifacts/connection_test.mp4\"></video>\n\n<a href=\"/opt/cursor/artifacts/report.html\">Styled report</a>";

#[derive(Clone, Copy)]
pub(super) enum Sample {
    ToolsRich,
    ToolCalls,
    SubtaskResults,
    Render,
    Context,
    Attach,
    Browser,
    CloudFiles,
}

impl Turn<'_> {
    pub(super) async fn display(&mut self, sample: Sample) -> Result<(), Stop> {
        match sample {
            Sample::ToolsRich => self.tools_rich_sample().await,
            Sample::ToolCalls => self.tool_calls_sample().await,
            Sample::SubtaskResults => self.subtask_results_sample().await,
            Sample::Render => self.render_sample().await,
            Sample::Browser => self.browser_sample().await,
            Sample::Context => self.context_sample().await,
            Sample::CloudFiles => self.cloud_files_sample().await,
            Sample::Attach
                if self.variant == Some(Variant::Demo) && self.attachments.is_empty() =>
            {
                self.attachment_demo().await
            }
            Sample::Attach => self.attachment_list_sample().await,
        }
    }

    async fn cloud_files_sample(&mut self) -> Result<(), Stop> {
        let folder = "/opt/cursor/artifacts";
        for (name, text) in [("report.md", CLOUD_REPORT), ("report.html", SAMPLE_PAGE)] {
            let path = format!("{folder}/{name}");
            self.emit(DriverEvent::CloudFile {
                path: path.clone(),
                bytes: text.into(),
            });
            let key = self.key("file");
            let body = self.edit(ActionCode::Create, &path, None, "", text);
            self.tool(&key, ItemStatus::Completed, body);
        }
        let desktop = format!("{folder}/desktop.png");
        self.emit(DriverEvent::CloudFile {
            path: desktop.clone(),
            bytes: STANDARD.decode(SAMPLE_PNG).unwrap_or_default(),
        });
        let key = self.key("image");
        self.tool(
            &key,
            ItemStatus::Completed,
            ItemBody::Generic {
                viewed_image_path: Some(desktop.clone()),
                server: None,
                input: None,
                action: ActionCode::Read,
                tool: "read_file".into(),
                target: Some(desktop),
                result: None,
            },
        );
        self.message(CLOUD_ANSWER).await
    }

    async fn tools_rich_sample(&mut self) -> Result<(), Stop> {
        self.tools(Gating::Direct, concat!(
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
        self.show_sample_image();
        self.show_sample_lookups();
        self.message("Tool inspection complete. One command failed.")
            .await
    }

    async fn tool_calls_sample(&mut self) -> Result<(), Stop> {
        let found = |query: &str, names: &[&str]| {
            ItemBody::generic(
                ActionCode::Call,
                "ToolSearch",
                Some(query.into()),
                Some(json!({"matches": names, "query": query, "total_deferred_tools": 83})),
            )
            .with_input(&json!({"query": query, "max_results": 5}))
        };
        let issue = json!({
            "title": "Parser keeps spaces around the separator", "labels": ["bug", "parser"],
            "priority": 2, "assignee": {"team": "core"}
        });
        let created = json!({
            "content": [
                {"type": "text", "text": "## Created issue 48\n\n- **State:** open\n- **Team:** core"},
                {"type": "image", "mimeType": "image/png", "data": SAMPLE_PNG},
                {"type": "resource_link", "uri": "https://tracker.example/issues/48", "name": "Issue 48"}
            ],
            "structuredContent": {"id": 48, "state": "open", "history": [{"at": 1, "by": "agent"}]}
        });
        let refused = json!({
            "isError": true,
            "content": [{"type": "text", "text": "{\"code\":\"rate_limited\",\"message\":\"Try again in a minute\"}"}]
        });
        let tracker = |tool, input: &serde_json::Value, result| {
            crate::tool::mcp_body("acme_tracker", tool, input, Some(result))
        };
        for (status, body) in [
            (
                ItemStatus::Completed,
                found(
                    "browser screenshot",
                    &[
                        "mcp__s1code__preview_snapshot",
                        "mcp__acme_tracker__attach_image",
                    ],
                ),
            ),
            (ItemStatus::Completed, found("quantum billing", &[])),
            (
                ItemStatus::Completed,
                tracker("create_issue", &issue, created),
            ),
            (
                ItemStatus::Failed,
                tracker("list_issues", &json!({"query": "parser"}), refused),
            ),
        ] {
            let key = self.key("call");
            self.tool(&key, status, body);
        }
        self.mcp_call("s1_thread_search", json!({"query": "parser", "limit": 3}))
            .await?;
        self.mcp_call(
            "delegate_task",
            json!({"task": "Review the parser", "title": "Review the parser", "target": {"providerInstanceId": "missing-agent"}}),
        )
        .await?;
        self.message("Every kind of tool call is above.").await
    }

    async fn subtask_results_sample(&mut self) -> Result<(), Stop> {
        for (title, model) in [
            ("Review the notes", "markdown"),
            ("Check the build", "error"),
        ] {
            self.mcp_call(
                "delegate_task",
                json!({"task": title, "title": title, "target": {"model": model}, "mode": "async"}),
            )
            .await?;
        }
        self.message("Both subtasks are running.").await
    }

    fn sample_image(&self) -> Option<std::path::PathBuf> {
        let image_bytes = r##"<svg xmlns="http://www.w3.org/2000/svg" width="360" height="160" viewBox="0 0 360 160"><rect width="360" height="160" rx="16" fill="#e8eefb"/><rect x="22" y="57" width="130" height="46" rx="8" fill="#365cb2"/><rect x="208" y="57" width="130" height="46" rx="8" fill="#365cb2"/><path d="M161 80h37m-7-7 7 7-7 7" fill="none" stroke="#365cb2" stroke-width="3"/><text x="87" y="86" fill="white" text-anchor="middle" font-family="sans-serif" font-size="17">Input</text><text x="273" y="86" fill="white" text-anchor="middle" font-family="sans-serif" font-size="17">Parsed pair</text></svg>"##;
        let path = self.cwd.join("parser-flow.svg");
        let written = std::fs::OpenOptions::new()
            .write(true)
            .create_new(true)
            .open(&path)
            .and_then(|mut file| file.write_all(image_bytes.as_bytes()));
        (written.is_ok() || path.is_file()).then_some(path)
    }

    fn show_sample_image(&mut self) {
        let image = "parser-flow.svg";
        if self.sample_image().is_some() {
            let key = self.key("image");
            self.tool(
                &key,
                ItemStatus::Completed,
                ItemBody::Generic {
                    viewed_image_path: Some(image.into()),
                    server: None,
                    input: None,
                    action: ActionCode::Read,
                    tool: "view_image".into(),
                    target: Some(image.into()),
                    result: None,
                },
            );
        }
    }

    fn show_sample_lookups(&mut self) {
        let preview_image = json!({"type":"image","mimeType":"image/png","data":SAMPLE_PNG});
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
                ItemBody::generic(action, tool, Some(target.into()), Some(result)),
            );
        }
    }

    fn probe_origin(&self) -> Option<&str> {
        self.prompt
            .split_whitespace()
            .find_map(|word| word.strip_prefix("probe="))
            .filter(|origin| origin.starts_with("http://127.0.0.1:"))
            .map(|origin| origin.trim_end_matches('/'))
    }

    fn probe(&self) -> String {
        self.probe_origin()
            .unwrap_or("https://example.invalid")
            .to_owned()
    }

    async fn browser_sample(&mut self) -> Result<(), Stop> {
        if !self.attachments.is_empty() {
            return self.attachment_list_sample().await;
        }
        let Some(url) = self
            .probe_origin()
            .and_then(s1_protocol::browser::web_url)
            .filter(s1_protocol::browser::is_loopback)
        else {
            return self.message("Pass probe=http://127.0.0.1:<port> for a preview. Add open to show the URL locally.").await;
        };
        if self.prompt.split_whitespace().any(|part| part == "open") {
            self.mcp_call("preview_open", json!({"url":url.as_str(),"show":true}))
                .await?;
        }
        self.message(&format!(
            "Ready to review. [Open preview]({url})\n\n{url}\n\n`{url}`"
        ))
        .await
    }

    fn workspace_text(&self, option: &str) -> Option<String> {
        let path = self
            .prompt
            .split_whitespace()
            .find_map(|word| word.strip_prefix(option))?;
        std::fs::read_to_string(self.cwd.join(path)).ok()
    }

    async fn render_sample(&mut self) -> Result<(), Stop> {
        let probe = self.probe();
        let page = match (self.workspace_text("page="), self.probe_origin()) {
            (Some(page), _) => page,
            (None, Some(origin)) => HOSTILE_PAGE.replace("{probe}", origin),
            (None, None) => SAMPLE_PAGE.to_owned(),
        };
        self.mcp_call(
            "html_render",
            json!({
                "title": "Parser report",
                "height": 240,
                "html": page,
            }),
        )
        .await?;
        if self
            .prompt
            .split_whitespace()
            .any(|word| word == "page-only")
        {
            return self.message("The parser report is above.").await;
        }
        if let Some(answer) = self.workspace_text("answer=") {
            return self.message(&answer).await;
        }
        let image = self
            .sample_image()
            .map(|path| format!("![Parser flow](<{}>)\n\n", path.display()))
            .unwrap_or_default();
        let example = format!(
            "## Render samples\n\nThe parser lives in [parser.rs](src/parser.rs), configured by [Cargo.toml](Cargo.toml) and described in [README.md](README.md). It shipped in https://github.com/example/parser/pull/12 for https://github.com/example/parser/issues/4.\n\n{image}![Missing preview](missing-preview.png)\n\n```mermaid\nflowchart LR\n  Input --> Parser --> Output\n```\n\n{}\n\n```html\n<article><h1>Parser report</h1></article>\n```\n\n```html\n<script>void 0</script><img src=\"{probe}/preview.png\">\n```\n\n```text\n{}\n```",
            HOSTILE_DIAGRAM.replace("{probe}", &probe),
            "large block\n".repeat(768)
        );
        self.message(&example).await
    }

    async fn context_sample(&mut self) -> Result<(), Stop> {
        match self.variant {
            Some(Variant::Compact) => self.context /= 4,
            Some(Variant::Reset) => {
                self.context = 1_200;
                let key = self.key("context");
                self.tool(
                    &key,
                    ItemStatus::Completed,
                    ItemBody::ContextReset {
                        reason: ContextResetReason::UserRequested,
                        handoff: None,
                    },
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

    async fn attachment_list_sample(&mut self) -> Result<(), Stop> {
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
        lines.extend(
            linked_files(self.prompt)
                .chain(mentioned_paths(self.prompt))
                .map(|path| format!("- @{path}")),
        );
        if lines.len() == 1 {
            lines.push("No attachments or file mentions.".into());
        }
        self.message(&lines.join("\n")).await
    }
}

fn linked_files(prompt: &str) -> impl Iterator<Item = &str> {
    prompt
        .split("](./")
        .skip(1)
        .filter_map(|rest| rest.split_once(')').map(|(path, _)| path))
        .filter(|path| !path.is_empty() && !path.contains(char::is_whitespace))
}

fn mentioned_paths(prompt: &str) -> impl Iterator<Item = &str> {
    let mut in_mention = false;
    prompt.lines().filter_map(move |line| {
        if line.starts_with("<context ") {
            in_mention = line.starts_with("<context kind=\"mention\"") && !line.ends_with("/>");
            return None;
        }
        if line == "</context>" {
            in_mention = false;
            return None;
        }
        line.strip_prefix("path: ").filter(|_| in_mention)
    })
}
