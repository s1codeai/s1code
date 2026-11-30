pub mod client;
pub mod diff;
pub mod jsonrpc;
pub mod normalize;
pub mod output;
pub mod registry;
pub mod terminal;

pub use acp_schema::v1 as schema;
pub use client::{AcpClient, AgentCommand, AgentEvent, AgentProcess, TerminalRequest, classify};
pub use jsonrpc::{Direction, Incoming, JsonRpcError, RpcFailure, RpcPeer, Tap};
pub use normalize::{
    MetaState, NormalizeContext, ToolCallTracker, Tracked, normalize, normalize_items,
    normalize_tool_call,
};
pub use output::HeadTail;
pub use registry::{AgentRegistry, AgentSpec};
pub use terminal::{TerminalEvent, TerminalManager, TerminalSnapshot};
