pub mod catalog;
pub mod delegation;
pub mod handler;
pub mod instructions;
pub mod registry;
pub mod server;
pub mod time;
pub mod tools;

use std::sync::Mutex;

pub use registry::{Capability, Registry, Scope};

pub const SERVER_NAME: &str = "s1code";
pub const DIRECT_SERVER_NAME: &str = "s1code-direct";
pub const DIRECT_TOOLS: [&str; 2] = ["s1_thread_wait", "delegate_task"];
pub const TOOL_TIMEOUT_SECS: u64 = 65 * 60;

#[derive(Default)]
pub struct Mcp {
    pub registry: Registry,
    endpoint: Mutex<Option<String>>,
}

impl Mcp {
    pub fn endpoint(&self) -> Option<String> {
        self.endpoint
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .clone()
    }

    pub fn set_endpoint(&self, endpoint: String) {
        *self.endpoint.lock().unwrap_or_else(|e| e.into_inner()) = Some(endpoint);
    }
}

pub fn thread_link(thread_id: &str) -> String {
    format!("<s1-thread://v1/{thread_id}>")
}
