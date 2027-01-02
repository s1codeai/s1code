pub mod attachment;
pub mod audio;
pub mod delegation;
pub mod diff;
pub mod driver;
pub mod events;
pub mod exposure;
#[cfg(any(test, feature = "fake-agent"))]
pub mod fake;
pub mod http;
pub mod instructions;
pub mod json;
pub mod output;
pub mod output_pace;
pub mod process;
pub mod question;
pub mod registry;
pub mod runtime_info;
pub mod setup;
pub mod shell_env;
pub mod stdio;
#[cfg(any(test, feature = "testing"))]
pub mod testing;
pub mod text;
pub mod tool;
pub mod version;

pub use attachment::SavedAttachment;
pub use driver::{
    ApprovalRequest, BackgroundTask, BoxFuture, DriverCommand, DriverEvent, DriverHandle,
    Instruction, LaunchCommand, McpServerConfig, Prompt, Provider, ProviderAccount, ProviderStatus,
    SessionConfig, StartError, SubagentUpdate, TurnOptions,
};
pub use events::EventSink;
pub use exposure::{
    DEFERRED_DIRECT_TOOLS, TOOL_CALL, TOOL_EXPOSURE_HEADER, TOOL_SEARCH, ToolExposure,
};
pub use instructions::{AcpInstructionState, acp_prompt_with_instructions};
pub use output::HeadTail;
pub use output_pace::{Generated, OutputPace};
pub use registry::{AgentRegistry, AgentSpec};
pub use runtime_info::{RUNTIME_KEY, RuntimeInfo};
pub use s1_protocol::model::AgentKind;
pub use shell_env::{Env, expand_home, expand_home_in};
pub use stdio::{ChildLines, JsonLines, spawn_piped, start_error};
pub use text::{Searched, TextError, TextRequest};
pub use version::cli_version;

pub async fn canonicalize_async(
    path: impl AsRef<std::path::Path>,
) -> std::io::Result<std::path::PathBuf> {
    let path = path.as_ref().to_owned();
    tokio::task::spawn_blocking(move || s1_protocol::platform::canonicalize(path)).await?
}
