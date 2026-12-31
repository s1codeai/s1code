use super::*;
use crate::{
    git::handoff as checkout,
    store::{NewThread, handoff::Arrival},
};
use s1_protocol::model::{Actor, CreationSource};
use wire::{Answer, Contents, Message};

fn validate(
    engine: &Engine,
    access: Access,
    contents: &Contents,
) -> Result<PermissionMode, Problem> {
    let limit = access.limit().ok_or(Problem::ReadOnly)?;
    if contents.mode > limit {
        return Err(Problem::Access);
    }
    if uuid::Uuid::parse_str(&contents.source).is_err()
        || !contents.thread.as_str().starts_with(ThreadId::PREFIX)
        || contents.thread.as_str().len() > 128
        || contents
            .thread
            .as_str()
            .chars()
            .any(|c| !c.is_ascii_alphanumeric() && c != '_' && c != '-')
        || contents.label.len() > 512
        || contents.label.chars().any(char::is_control)
        || contents.title.len() > 16 * 1024
        || contents.agent.len() > 256
        || [&contents.model, &contents.effort, &contents.tier]
            .into_iter()
            .flatten()
            .any(|s| s.chars().any(char::is_control) || s.len() > 1024)
        || contents.continuation.trim().is_empty()
        || contents.continuation.chars().count() > MAX_PROMPT
        || contents.messages.len() > MAX_MESSAGES
        || contents
            .messages
            .iter()
            .any(|m| m.text.chars().count() > MAX_TEXT)
        || serde_json::to_vec(&contents.messages)
            .map_err(|_| Problem::Invalid)?
            .len()
            > MAX_HISTORY
    {
        return Err(Problem::Invalid);
    }
    let agent = engine
        .agents()
        .into_iter()
        .find(|a| a.agent_id == contents.agent && a.enabled && crate::mcp::tools::agent_ready(a))
        .ok_or(Problem::Agent)?;
    let model = agent.chosen_model(contents.model.as_deref(), None);
    if (!agent.models.is_empty() && contents.model.is_some() && model.is_none())
        || (contents.interaction == InteractionMode::Plan && !agent.capabilities.plan)
        || contents
            .tier
            .as_deref()
            .is_some_and(|tier| !model.is_some_and(|m| m.supports_tier(tier)))
    {
        return Err(Problem::Agent);
    }
    let mode = agent.capabilities.narrow(contents.mode);
    if !agent.capabilities.permission_modes.contains(&mode) {
        return Err(Problem::Agent);
    }
    Ok(mode)
}

enum Placed {
    Git(Box<checkout::Imported>),
    Scratch(tempfile::TempDir),
}

impl Placed {
    async fn prepare(
        engine: &Engine,
        data: Bytes,
        contents: &Contents,
        thread: &mut ThreadSummary,
        project: &ProjectSummary,
    ) -> Result<Self, Problem> {
        let root = Path::new(&project.workspace_root);
        if let Some(manifest) = &contents.git {
            let imported = checkout::apply(engine, root, manifest, &data).await?;
            thread.branch = imported.branch.clone();
            thread.worktree_path = Some(imported.tree.path.to_string_lossy().into_owned());
            Ok(Self::Git(Box::new(imported)))
        } else {
            let temp = crate::scratch::incoming_folder(
                root,
                &thread.title,
                &thread.thread_id,
                thread.created_at,
            )
            .map_err(|_| Problem::Storage)?;
            let folder = tokio::task::spawn_blocking(move || {
                scratch::unpack(&data, temp.path()).map_err(|_| Problem::UnsafeFolder)?;
                Ok::<_, Problem>(temp)
            })
            .await
            .map_err(|_| Problem::Storage)??;
            thread.worktree_path = Some(folder.path().to_string_lossy().into_owned());
            Ok(Self::Scratch(folder))
        }
    }

    async fn finish(self, engine: &Engine, accepted: bool) {
        match self {
            Self::Git(placed) if accepted => placed.finish(engine).await,
            Self::Git(placed) => placed.undo(engine).await,
            Self::Scratch(folder) if accepted => {
                let _path = folder.keep();
            }
            Self::Scratch(folder) => {
                if let Err(error) = folder.close() {
                    tracing::warn!(%error,"could not remove a refused scratch move")
                }
            }
        }
    }
}

fn history(messages: Vec<Message>) -> Vec<(i64, ItemBody)> {
    messages
        .into_iter()
        .map(|m| {
            let body = if m.user {
                ItemBody::UserMsg {
                    text: m.text,
                    client_msg_id: None,
                    delegated_from: None,
                    moved_from: None,
                    attachments: Vec::new(),
                    context: None,
                    selection: None,
                }
            } else {
                ItemBody::AgentMsg { text: m.text }
            };
            (m.at, body)
        })
        .collect()
}

async fn import(
    engine: &Engine,
    session: &str,
    access: Access,
    key: &str,
    mut contents: Contents,
    data: Bytes,
) -> Result<ThreadId, Problem> {
    let mode = validate(engine, access, &contents)?;
    let project = match (&contents.git, &contents.project) {
        (Some(_), Some(id)) => engine
            .store()
            .project(id)
            .ok()
            .filter(|project| !project.is_scratch())
            .ok_or(Problem::Project)?,
        (None, None) => engine
            .ensure_scratch_project()
            .await
            .map_err(|_| Problem::UnsafeFolder)?,
        _other => return Err(Problem::Invalid),
    };
    let id = ThreadId::new();
    let mut thread = NewThread {
        title: contents.title.clone(),
        project_id: project.project_id.clone(),
        parent_thread_id: None,
        permission_mode: mode,
        interaction_mode: contents.interaction,
        agent_id: contents.agent.clone(),
        model_id: contents.model.clone(),
        effort: contents.effort.clone(),
        service_tier: contents.tier.clone(),
        created_by: Actor::Agent,
        creation_source: CreationSource::Mcp,
    }
    .summary(id.clone(), engine.clock().now_ms());
    thread.handoff = Some(Box::new(State {
        id: contents.id.to_string(),
        phase: Phase::Received,
        environment_id: contents.source.clone(),
        label: contents.label.clone(),
        project_id: None,
        other_thread: Some(contents.thread.clone()),
        item_id: None,
        error: None,
        fenced: access != Access::FullAccess,
        after_seq: 0,
    }));
    if access != Access::FullAccess
        && let Some(git) = contents.git.as_mut()
    {
        git.fence();
    }
    let branches = contents
        .git
        .as_ref()
        .map(checkout::Manifest::branches)
        .unwrap_or_default();
    let placed = Placed::prepare(engine, data, &contents, &mut thread, &project).await?;
    let mut messages = history(contents.messages);
    if !branches.is_empty() {
        let names = branches.join(", ");
        let text = format!(
            "Subagents stayed on the source machine. Their separate checkouts arrived as local branches including their unpublished work. Branches carried by this move include {names}."
        );
        messages.insert(
            messages.len().saturating_sub(2),
            (thread.created_at, ItemBody::AgentMsg { text }),
        );
    }
    let accepted = engine
        .store()
        .receive_handoff(Arrival {
            thread,
            root: &project.workspace_root,
            receipt: key,
            session,
            messages,
            branches,
            continuation: &contents.continuation,
            received_at: engine.clock().now_ms(),
        })
        .map_err(storage);
    placed.finish(engine, accepted.is_ok()).await;
    let saved = accepted?;
    engine.hub().thread_upserted(&saved);
    engine.wake(&id);
    Ok(id)
}

pub(super) async fn receive(
    engine: &Engine,
    session: &str,
    access: Access,
    key: uuid::Uuid,
    contents: Option<Contents>,
    data: Bytes,
) -> Result<Answer, Problem> {
    if access.limit().is_none() {
        return Err(Problem::ReadOnly);
    }
    let receipt = format!("handoff:{key}");
    let _guard = engine.reserve_request(&receipt).await;
    if engine
        .store()
        .command_owner(session, engine.clock().now_ms())
        .map_err(storage)?
        .is_none()
    {
        return Err(Problem::Access);
    }
    if let Some(value) = engine.store().receipt(&receipt).map_err(storage)? {
        return if value.is_null() {
            Ok(Answer::Refused(Problem::Interrupted))
        } else {
            serde_json::from_value(value)
                .map(Answer::Committed)
                .map_err(|_| Problem::Storage)
        };
    }
    if let Some(input) = contents {
        return import(engine, session, access, &receipt, input, data)
            .await
            .map(Answer::Committed);
    }
    engine
        .store()
        .save_receipt(&receipt, &Value::Null, engine.clock().now_ms())
        .map_err(storage)?;
    Ok(Answer::Refused(Problem::Interrupted))
}
