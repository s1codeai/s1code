use std::io::Write;

use rmcp::handler::server::wrapper::{Json, Parameters};
use rmcp::{ServiceExt, schemars, tool, tool_router, transport::stdio};
use serde::{Deserialize, Serialize};

#[derive(Deserialize, schemars::JsonSchema)]
struct ProbeInput {
    text: String,
}

#[derive(Serialize, schemars::JsonSchema)]
struct ProbeOutput {
    echo: String,
    token: Option<String>,
    pid: u32,
}

struct Probe;

fn log_line(line: serde_json::Value) {
    if let Ok(path) = std::env::var("S1_PROBE_LOG") {
        if let Ok(mut file) = std::fs::OpenOptions::new().create(true).append(true).open(path) {
            let _ = writeln!(file, "{line}");
        }
    }
}

#[tool_router(server_handler)]
impl Probe {
    #[tool(name = "s1_probe", description = "Echo the given text together with the bridge token seen by the server process")]
    fn probe(&self, Parameters(ProbeInput { text }): Parameters<ProbeInput>) -> Json<ProbeOutput> {
        let token = std::env::var("S1_BRIDGE_TOKEN").ok();
        log_line(serde_json::json!({"event": "call", "text": text, "token": token}));
        Json(ProbeOutput { echo: text, token, pid: std::process::id() })
    }
}

#[tokio::main]
async fn main() -> Result<(), Box<dyn std::error::Error>> {
    let args: Vec<String> = std::env::args().skip(1).collect();
    log_line(serde_json::json!({
        "event": "start",
        "pid": std::process::id(),
        "args": args,
        "token_present": std::env::var("S1_BRIDGE_TOKEN").is_ok(),
    }));
    let service = Probe.serve(stdio()).await?;
    service.waiting().await?;
    log_line(serde_json::json!({"event": "stop", "pid": std::process::id()}));
    Ok(())
}
