pub mod acp_registry;
pub mod attachment;
pub mod checkpoint;
pub mod connect;
pub mod context;
pub mod error;
pub mod event;
pub mod forge_list;
pub mod git_action;
pub mod git_history;
pub mod ids;
pub mod issue;
pub mod item;
mod macros;
pub mod model;
pub mod model_selection;
pub mod onboarding;
pub mod ops;
pub mod permission;
pub mod project_clone;
pub mod pull_request;
pub mod remote;
pub mod rpc;
pub mod schedule;
pub mod settings;
pub mod shell;
pub mod source_control;
pub mod steward;
pub mod task;
pub mod terminal;
pub mod update;
pub mod version;
pub mod workbench;
pub mod worktree;

pub use error::{ErrorCode, RpcError};
pub use event::{EnvEvent, PermissionOutcome, ThreadEvent};
pub use ids::{
    ClientMsgId, ItemId, ProjectId, ProposalId, RequestId, ScheduledRunId, ScheduledTaskId, TaskId,
    ThreadId, TurnId,
};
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
