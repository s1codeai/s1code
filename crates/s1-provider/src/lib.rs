pub mod attachment;
pub mod context;
pub mod delegation;
pub mod diff;
pub mod driver;
#[cfg(any(test, feature = "fake-agent"))]
pub mod fake;
pub mod output;
pub mod registry;
pub mod shell_env;
pub mod text;
pub mod version;

pub use attachment::SavedAttachment;
pub use driver::{
    ApprovalRequest, BackgroundTask, BoxFuture, DriverCommand, DriverEvent, DriverHandle,
    Instruction, LaunchCommand, McpServerConfig, Provider, ProviderAccount, ProviderStatus,
    SessionConfig, StartError, SubagentUpdate, TurnOptions, wrap_instructions,
};
pub use output::HeadTail;
pub use registry::{AgentRegistry, AgentSpec};
pub use s1_protocol::model::AgentKind;
pub use shell_env::{Env, expand_home};
pub use text::{TextError, TextRequest};
pub use version::cli_version;
