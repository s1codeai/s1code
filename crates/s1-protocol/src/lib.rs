pub mod acp_registry;
pub mod asset;
pub mod attachment;
pub mod browser;
pub mod checkpoint;
pub mod conditional;
pub mod connect;
pub mod context;
pub mod env_sync;
pub mod error;
pub mod event;
pub mod forge_list;
pub mod git_action;
pub mod git_history;
pub mod handoff;
pub mod host;
pub mod ids;
pub mod issue;
pub mod item;
mod macros;
pub mod message;
pub mod model;
pub mod model_selection;
pub mod onboarding;
pub mod ops;
pub mod peer;
pub mod permission;
pub mod platform;
pub mod project_clone;
pub mod pull_request;
pub mod remote;
pub mod review;
pub mod review_guide;
pub mod rpc;
pub mod settings;
pub mod shell;
pub mod source_control;
pub mod task;
pub mod terminal;
pub mod tool_result;
pub mod update;
pub mod version;
pub mod wake;
pub mod workbench;
pub mod workstream;
pub mod worktree;

pub use error::{ErrorCode, RpcError};
pub use event::{EnvEvent, PermissionOutcome, ThreadEvent};
pub use ids::{ClientMsgId, ItemId, ProjectId, RequestId, TaskId, ThreadId, TurnId};
pub use item::{ActionCode, Item, ItemBody, ItemStatus};
pub use model::{
    AgentInfo, AgentKind, AgentStatus, LimitWindow, LimitWindowKind, ModelInfo, PendingPermission,
    ProjectKind, ProjectSummary, ProviderCatalog, ProviderSkill, ServiceTier, SkillScope,
    SlashCommand, SlashCommandInput, ThreadStatus, ThreadSummary, Timestamp, UsageLimits,
    WorkspaceCatalog, WorkspaceCatalogParams, now_ms,
};
pub use permission::{Decision, PermissionMode, SessionScope, Verdict};
pub use rpc::{ClientMessage, EventFrame, Op, Request, Response, ServerMessage, StreamId};
pub use settings::{
    AgentSettings, ChatDefaults, FollowUp, Maintenance, Settings, SettingsUpdateParams,
};
pub use version::{PROTOCOL_VERSION, ProtocolVersion};
