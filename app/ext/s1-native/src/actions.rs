use s1_client_core::ask::{Reply, Settlement};
use s1_client_core::draft::Draft;
use s1_client_core::{ClientStore, EnvChange, FrameChange, ThreadChange};
use s1_protocol::attachment::AttachmentRejection;
use s1_protocol::ids::{ClientMsgId, ProjectId, ThreadId};
use s1_protocol::model::ProjectTrackedFolder;
use s1_protocol::ops::{
    DaemonInfoGet, DaemonRestart, EditParams, EditReceipt, Empty, EnvEdit, MessageAccepted,
    MessageSend, MessageSendParams, PermissionResolve, ProjectAddCheckout,
    ProjectAddCheckoutParams, ProjectCreate, ProjectCreateParams, ProjectUpdate,
    ProjectUpdateParams, QuestionAnswer, QuestionDismiss, QueueAction, QueueUpdate,
    QueueUpdateParams, SecretAnswer, SettingsUpdate, ThreadCreate, ThreadCreateParams,
    ThreadDelete, ThreadFork, ThreadProvision, ThreadProvisionParams, ThreadUpdate,
    ThreadUpdateParams, WorkspaceStrategy, WorkstreamCreate,
};
use s1_protocol::ops::{MessageDispatch, MessageDispatchParams, ThreadLaunch, ThreadLaunchParams};
use s1_protocol::settings::SettingsUpdateParams;
use s1_protocol::workbench::ThreadForkParams;
use s1_protocol::workstream::WorkstreamCreateParams;
use s1_protocol::{ErrorCode, ItemId, Op, RpcError};

use crate::bridge::ActionResult;
use crate::codes::FailureCode;
use crate::rpc::{self, Failure, thread_ref};
use crate::view::env::{self, DaemonInfoView, ModelSelectionView};
use crate::view::thread::{MessageOptions, ThreadOptions};
use crate::{background, drafts, live, topics, uploads};

pub fn failed(failure: Failure) -> ActionResult {
    let mut result = ActionResult::failed(failure.code);
    let detail = if matches!(
        failure.code,
        FailureCode::WorktreeFetchFailed | FailureCode::WorktreeCreateFailed
    ) {
        failure.text("detail")
    } else if failure.code == FailureCode::ScratchInsideCheckout {
        failure.text("repository")
    } else if matches!(
        failure.code,
        FailureCode::AttachmentRejected
            | FailureCode::ThreadChanged
            | FailureCode::DoneBlocked
            | FailureCode::InvalidParams
            | FailureCode::WorkstreamRefused
    ) {
        failure.text("reason")
    } else {
        None
    };
    result.detail = detail.map(str::to_owned);
    result
}

pub fn done<T>(result: Result<T, Failure>) -> ActionResult {
    match result {
        Ok(_) => ActionResult::ok(),
        Err(failure) => failed(failure),
    }
}

pub fn done_without_detail<T>(result: Result<T, impl Into<Failure>>) -> ActionResult {
    match result {
        Ok(_) => ActionResult::ok(),
        Err(failure) => ActionResult::failed(failure.into().code),
    }
}

pub fn created(result: Result<String, Failure>) -> ActionResult {
    match result {
        Ok(id) => ActionResult::with_id(id),
        Err(failure) => failed(failure),
    }
}

pub async fn perform<O: Op>(env_id: &str, params: &O::Params) -> ActionResult {
    done(rpc::call::<O>(env_id, params).await)
}

pub async fn update_queued(env_id: &str, update: QueueUpdateParams) -> ActionResult {
    let id = &update.thread_id;
    let withdrawn = match update.action {
        QueueAction::Remove => live::with_live(env_id, |live| {
            live.store.withdraw_queued(id, &update.item_id)
        })
        .flatten(),
        QueueAction::Edit | QueueAction::Restore | QueueAction::Send | QueueAction::Steer => None,
    };
    let Some(withdrawn) = withdrawn else {
        return perform::<QueueUpdate>(env_id, &update).await;
    };
    post_queue(env_id, id);
    let result = perform::<QueueUpdate>(env_id, &update).await;
    if !result.ok
        && live::with_live(env_id, |live| live.store.return_queued(id, withdrawn)) == Some(true)
    {
        post_queue(env_id, id);
    }
    result
}

pub async fn settle_ask(
    env_id: &str,
    thread_id: String,
    item_id: String,
    reply: Reply,
) -> ActionResult {
    let (id, item) = (ThreadId::from_raw(thread_id), ItemId::from_raw(item_id));
    if let Err(failure) = rpc::session(env_id) {
        return failed(failure);
    }
    let now = nsh_core::time::unix_ms() as i64;
    let settled = live::with_live(env_id, |live| {
        let (settlement, change) = live.store.settle_ask(&id, &item, reply, now)?;
        Some((live.generation, settlement, change))
    });
    let Some((generation, settlement, change)) = settled.flatten() else {
        return ActionResult::failed(FailureCode::AlreadyResolved);
    };
    topics::publish(env_id, &change);
    let result = match settlement {
        Settlement::Answer(params) => perform::<QuestionAnswer>(env_id, &params).await,
        Settlement::Dismiss(params) => perform::<QuestionDismiss>(env_id, &params).await,
        Settlement::Resolve(params) => perform::<PermissionResolve>(env_id, &params).await,
        Settlement::Secret(params) => perform::<SecretAnswer>(env_id, &params).await,
        Settlement::Post(post, edit) => {
            let project = id.to_string();
            done(crate::workstream::edit_post(env_id, project, post.into_string(), edit).await)
        }
    };
    if !result.ok {
        let taken_back = live::with_live(env_id, |live| {
            (live.generation == generation).then(|| live.store.take_back_ask(&id, &item))
        });
        if let Some(change) = taken_back.flatten().flatten() {
            topics::publish(env_id, &change);
        }
    }
    result
}

fn post_queue(env_id: &str, id: &ThreadId) {
    let change = ThreadChange {
        queue_changed: true,
        ..Default::default()
    };
    post_message(env_id, id, change);
}

pub fn thread_patch(thread_id: String) -> ThreadUpdateParams {
    ThreadUpdateParams::new(ThreadId::from_raw(thread_id))
}

fn optional(value: String) -> Option<String> {
    Some(value).filter(|v| !v.trim().is_empty())
}

pub async fn update_settings(env_id: &str, patch: &str) -> Result<(), Failure> {
    rpc::environment(env_id)?;
    let params: SettingsUpdateParams =
        serde_json::from_str(patch).map_err(|_| FailureCode::InvalidParams)?;
    save_settings(env_id, params).await
}

async fn preview_change<O: Op>(
    env_id: &str,
    change: O::Params,
    begin: fn(&mut ClientStore, &O::Params) -> Result<Option<u64>, ErrorCode>,
    finish: impl FnOnce(&mut ClientStore, u64, Option<EditReceipt<O::Output>>) -> bool,
    publish: fn(&str),
) -> Result<(), Failure> {
    let session = rpc::session(env_id)?;
    let (generation, edit) = live::with_live(env_id, |slot| {
        (slot.generation, begin(&mut slot.store, &change))
    })
    .ok_or(FailureCode::Disconnected)?;
    let ticket = edit.map_err(FailureCode::from)?;
    if ticket.is_some() {
        publish(env_id);
    }
    let params = EditParams {
        change,
        receipt_only: true,
    };
    let (receipt, result) = match session.request::<EnvEdit<O>>(&params).await {
        Ok(output) => (Some(output), Ok(())),
        Err(error) => (None, Err(Failure::from(error))),
    };
    if let Some(ticket) = ticket
        && live::with_live(env_id, |slot| {
            slot.generation == generation && finish(&mut slot.store, ticket, receipt)
        }) == Some(true)
    {
        publish(env_id);
    }
    result
}

pub async fn save_settings(env_id: &str, change: SettingsUpdateParams) -> Result<(), Failure> {
    preview_change::<SettingsUpdate>(
        env_id,
        change,
        ClientStore::begin_preferences,
        ClientStore::finish_preferences,
        topics::post_settings,
    )
    .await
}

pub async fn update_project(env_id: &str, params: ProjectUpdateParams) -> Result<(), Failure> {
    let id = params.project_id.clone();
    preview_change::<ProjectUpdate>(
        env_id,
        params,
        ClientStore::begin_project_edit,
        |store, ticket, receipt| store.finish_project_edit(&id, ticket, receipt),
        topics::post_projects,
    )
    .await
}

pub async fn create_project(
    env_id: &str,
    workspace_root: String,
    name: Option<String>,
    tracked_folders: Vec<ProjectTrackedFolder>,
    repository_key: Option<String>,
) -> Result<String, Failure> {
    rpc::environment(env_id)?;
    if workspace_root.trim().is_empty() {
        return Err(FailureCode::InvalidParams.into());
    }
    let params = ProjectCreateParams {
        workspace_root,
        name: name.filter(|name| !name.trim().is_empty()),
        default_agent_id: None,
        tracked_folders,
    };
    let project = match repository_key {
        Some(repository_key) => {
            rpc::call::<ProjectAddCheckout>(
                env_id,
                &ProjectAddCheckoutParams {
                    project: params,
                    repository_key,
                },
            )
            .await?
        }
        None => rpc::call::<ProjectCreate>(env_id, &params).await?,
    };
    Ok(project.project_id.to_string())
}

pub async fn rename_project(env_id: &str, project_id: String, name: String) -> Result<(), Failure> {
    rpc::environment(env_id)?;
    if name.trim().is_empty() {
        return Err(FailureCode::InvalidParams.into());
    }
    let params = ProjectUpdateParams {
        project_id: ProjectId::from_raw(project_id),
        name: Some(name),
        default_agent_id: None,
        worktree_sparse_patterns_path: None,
        tracked_folders: None,
    };
    update_project(env_id, params).await
}

fn create_params(
    project_id: String,
    agent_id: String,
    options: ThreadOptions,
) -> Result<ThreadCreateParams, Failure> {
    Ok(ThreadCreateParams {
        workspace_strategy: options
            .workspace
            .map(WorkspaceStrategy::try_from)
            .transpose()?,
        project_id: ProjectId::from_raw(project_id),
        agent_id,
        title: optional(options.title),
        permission_mode: Some(options.permission_mode.into()),
        model_id: optional(options.model),
        effort: if options.service_tier.is_some() {
            Some(options.effort)
        } else {
            optional(options.effort)
        },
        service_tier: options.service_tier.and_then(optional),
        interaction_mode: Some(options.interaction_mode.into()),
    })
}

pub async fn create_workstream(
    env_id: &str,
    project_id: String,
    agent_id: String,
    start: crate::workstream::WorkstreamStart,
    options: ThreadOptions,
) -> Result<String, Failure> {
    if !capabilities(env_id).workstreams {
        return Err(FailureCode::DaemonUpdateRequired.into());
    }
    let command_id = options
        .command_id
        .clone()
        .map_or_else(live::client_msg_id, ClientMsgId::from_raw);
    let request = WorkstreamCreateParams {
        command_id,
        create: create_params(project_id, agent_id, options)?,
        look: start.look.into(),
        fallback_model: start.fallback_model.map(Into::into),
        goal: start.goal.and_then(optional),
    };
    let session = rpc::session(env_id)?;
    let thread = session
        .request_resilient::<WorkstreamCreate>(&request)
        .await?;
    Ok(thread.thread_id.to_string())
}

pub async fn create_thread(
    env_id: &str,
    project_id: String,
    agent_id: String,
    mut options: ThreadOptions,
) -> Result<String, Failure> {
    let command = options.command_id.take();
    let initial_message = options.initial_message.take();
    let params = create_params(project_id, agent_id, options)?;
    let thread = if let Some(key) = command {
        let session = rpc::session(env_id)?;
        let request = ThreadLaunchParams {
            command_id: ClientMsgId::from_raw(key),
            provision: ThreadProvisionParams {
                generate_title: initial_message.is_some(),
                create: params,
                initial_message,
            },
        };
        let thread = session.request_resilient::<ThreadLaunch>(&request).await?;
        if let Some(text) = request.provision.initial_message {
            let id = &thread.thread_id;
            let message = s1_client_core::outbox::draft_message(
                id.clone(),
                ClientMsgId::initial(id),
                &Default::default(),
                text,
            );
            preview_initial(env_id, message);
        }
        thread
    } else if matches!(
        params.workspace_strategy,
        Some(WorkspaceStrategy::Worktree { .. })
    ) {
        let params = ThreadProvisionParams {
            generate_title: initial_message.is_some(),
            create: params,
            initial_message,
        };
        rpc::call::<ThreadProvision>(env_id, &params).await?
    } else {
        rpc::call::<ThreadCreate>(env_id, &params).await?
    };
    Ok(thread.thread_id.to_string())
}

fn preview_initial(env_id: &str, message: MessageSendParams) {
    let id = message.thread_id.clone();
    if let Some(change) = live::with_live(env_id, |l| {
        if l.store.thread(&id).is_some_and(|thread|thread.items().any(|item|matches!(&item.body,s1_protocol::item::ItemBody::UserMsg{client_msg_id:Some(key),..} if key==&message.client_msg_id))){
            return ThreadChange::default()
        }
        l.store
            .outbox(&id)
            .initial(message, nsh_core::time::unix_ms() as i64)
    }) {
        post_message(env_id, &id, change);
    }
}

pub(crate) fn capabilities(env_id: &str) -> s1_protocol::remote::Capabilities {
    crate::state::STATE.with_borrow(|s| {
        s.slots
            .get(env_id)
            .and_then(|slot| crate::updates::hello(s, slot))
            .map(|hello| hello.capabilities.clone())
            .unwrap_or_default()
    })
}

pub fn reliable(env_id: &str) -> bool {
    capabilities(env_id).reliable_dispatch
}

pub fn supports_result_context(env_id: &str) -> bool {
    capabilities(env_id).result_context
}

fn check_context(env_id: &str, draft: &Draft) -> Result<(), Failure> {
    if draft.has_results() && !supports_result_context(env_id) {
        return Err(FailureCode::ResultContextUnsupported.into());
    }
    Ok(())
}

pub(crate) fn publish_thread(env_id: &str, id: &ThreadId) {
    topics::publish(
        env_id,
        &FrameChange {
            env: EnvChange {
                threads: vec![id.clone()],
                ..Default::default()
            },
            ..Default::default()
        },
    );
}

pub async fn edit_thread(env_id: &str, params: &ThreadUpdateParams) -> Result<(), Failure> {
    edit_and_stage(env_id, params, None).await
}

pub async fn edit_and_stage(
    env_id: &str,
    params: &ThreadUpdateParams,
    prompt: Option<String>,
) -> Result<(), Failure> {
    let session = rpc::session(env_id)?;
    let (generation, edit) = live::with_live(env_id, |l| {
        (
            l.generation,
            l.store.begin_edit(params, nsh_core::time::unix_ms() as i64),
        )
    })
    .ok_or(FailureCode::Disconnected)?;
    let (ticket, params) = edit.map_err(FailureCode::from)?;
    publish_thread(env_id, &params.thread_id);
    let staged = prompt.map_or(Ok(()), |text| {
        stage(
            env_id,
            &params.thread_id,
            Draft::from_message(text, None),
            MessageOptions::default(),
        )
    });
    let result = match staged {
        Ok(()) => session
            .request::<ThreadUpdate>(&params)
            .await
            .map_err(Failure::from),
        Err(failure) => Err(failure),
    };
    let kept_back = live::with_live(env_id, |l| {
        (l.generation == generation).then(|| {
            l.store
                .finish_edit(&params.thread_id, ticket, result.as_ref().ok())
        })
    });
    publish_thread(env_id, &params.thread_id);
    if let Some(change) = kept_back.flatten().filter(|change| !change.is_empty()) {
        post_message(env_id, &params.thread_id, change);
    }
    deliver_later(env_id.to_owned(), params.thread_id.clone());
    result?;
    Ok(())
}

pub async fn rename_thread(env_id: &str, thread_id: String, title: String) -> Result<(), Failure> {
    rpc::environment(env_id)?;
    let title = title.trim().to_owned();
    if title.is_empty() {
        return Err(FailureCode::InvalidParams.into());
    }
    let params = ThreadUpdateParams {
        title: Some(title),
        ..thread_patch(thread_id)
    };
    edit_thread(env_id, &params).await?;
    Ok(())
}

pub async fn delete_thread(env_id: &str, thread_id: String) -> ActionResult {
    match rpc::call::<ThreadDelete>(env_id, &thread_ref(thread_id)).await {
        Ok(deleted) => deleted
            .worktree_path
            .map_or_else(ActionResult::ok, ActionResult::with_id),
        Err(failure) => failed(failure),
    }
}

pub async fn fork_thread(
    env_id: &str,
    parent_thread_id: String,
    title: Option<String>,
) -> Result<String, Failure> {
    let fork = ThreadForkParams {
        parent_thread_id: ThreadId::from_raw(parent_thread_id),
        title: title.and_then(optional),
    };
    let session = rpc::session(env_id)?;
    if !reliable(env_id) {
        let thread = session.request::<ThreadFork>(&fork).await?;
        return Ok(thread.thread_id.to_string());
    }
    loop {
        let parent = &fork.parent_thread_id;
        let launch = live::with_live(env_id, |l| {
            l.store.sides.begin(parent, live::client_msg_id())
        })
        .ok_or(FailureCode::Disconnected)?;
        let params = s1_protocol::ops::SideLaunchParams {
            fork: fork.clone(),
            command_id: launch.command.clone(),
        };
        let result = session
            .request_resilient::<s1_protocol::ops::SideLaunch>(&params)
            .await;
        let again = live::with_live(env_id, |l| {
            l.store.sides.starts_over(launch, result.as_ref())
        });
        if again != Some(true) {
            return Ok(result?.thread_id.to_string());
        }
    }
}

fn post_message(env_id: &str, id: &ThreadId, change: ThreadChange) {
    topics::publish(env_id, &FrameChange::of_thread(id.clone(), change));
}

pub fn stage_message(
    env_id: &str,
    id: ThreadId,
    text: String,
    options: MessageOptions,
) -> Result<(), Failure> {
    let key = options
        .draft_key
        .clone()
        .unwrap_or_else(|| drafts::key(env_id, id.as_str()));
    let mut original = drafts::draft(&key);
    original.set_text(text);
    stage(env_id, &id, original, options)?;
    drafts::replace(key, Draft::default());
    deliver_later(env_id.to_owned(), id);
    Ok(())
}

pub fn stage_text(
    env_id: &str,
    id: ThreadId,
    text: String,
    options: MessageOptions,
) -> Result<(), Failure> {
    stage_separate(env_id, id, Draft::from_message(text, None), options)
}

pub fn stage_separate(
    env_id: &str,
    id: ThreadId,
    draft: Draft,
    options: MessageOptions,
) -> Result<(), Failure> {
    stage(env_id, &id, draft, options)?;
    deliver_later(env_id.to_owned(), id);
    Ok(())
}

fn ready_to_send(env_id: &str, draft: &Draft) -> Result<(), Failure> {
    rpc::environment(env_id)?;
    if draft.text().trim().is_empty() && draft.attachments().is_empty() {
        return Err(FailureCode::EmptyMessage.into());
    }
    rpc::enabled(env_id)?;
    check_context(env_id, draft)?;
    uploads::commit(draft.attachments())
}

fn stage(
    env_id: &str,
    id: &ThreadId,
    original: Draft,
    options: MessageOptions,
) -> Result<(), Failure> {
    ready_to_send(env_id, &original)?;
    let mut message = s1_client_core::outbox::draft_message(
        id.clone(),
        live::client_msg_id(),
        &original,
        original.text().to_owned(),
    );
    message.title_seed = options.title_seed;
    message.fresh_context = options.fresh_context;
    message.follow_up = options.follow_up.map(Into::into);
    let change = live::with_live(env_id, |l| {
        l.store
            .stage_with_selection(
                message,
                original,
                options.selection.map(Into::into),
                nsh_core::time::unix_ms() as i64,
            )
            .map_err(FailureCode::from)
    })
    .ok_or(FailureCode::Disconnected)??;
    post_message(env_id, id, change);
    uploads::start(env_id);
    Ok(())
}

pub fn launch_draft(env_id: &str, key: String, launch: String) -> Result<(), Failure> {
    rpc::enabled(env_id)?;
    let draft = drafts::draft(&key);
    check_context(env_id, &draft)?;
    uploads::commit(draft.attachments())?;
    drafts::launch(key, launch);
    uploads::start(env_id);
    Ok(())
}

pub fn queue_launch(env_id: &str, launch: &str) -> Result<(), Failure> {
    ready_to_send(env_id, &drafts::draft(launch))?;
    drafts::queue_launch(launch).map_err(FailureCode::from)?;
    uploads::start(env_id);
    Ok(())
}

pub fn complete_launch(env_id: &str, id: &ThreadId, launch: &str, initial_staged: bool) {
    let key = drafts::key(env_id, id.as_str());
    let queued = drafts::complete_launch(launch, key.clone());
    if !initial_staged && queued.is_empty() {
        return;
    }
    let mut rest = queued.into_iter();
    while let Some(mut draft) = rest.next() {
        let options = MessageOptions {
            follow_up: Some(crate::codes::FollowUp::Queue),
            ..Default::default()
        };
        if let Err(error) = stage(env_id, id, draft.clone(), options) {
            for remaining in rest {
                draft.append(remaining);
            }
            draft.append(drafts::draft(&key));
            drafts::replace(key, draft);
            topics::post_delivery_failure(env_id, id, failed(error));
            break;
        }
    }
    deliver_later(env_id.to_owned(), id.clone());
}

pub fn stage_initial(
    env_id: &str,
    id: ThreadId,
    launch: &str,
    text: String,
    title_seed: String,
    selection: Option<ModelSelectionView>,
) -> Result<(), Failure> {
    rpc::environment(env_id)?;
    let held = drafts::launched(launch).ok_or(FailureCode::AlreadyResolved)?;
    let original = held.tail(&text);
    check_context(env_id, &original)?;
    let mut message = s1_client_core::outbox::draft_message(
        id.clone(),
        ClientMsgId::initial(&id),
        &original,
        text,
    );
    message.title_seed = Some(title_seed);
    let change = live::with_live(env_id, |l| {
        l.store
            .stage_with_selection(
                message,
                original,
                selection.map(Into::into),
                nsh_core::time::unix_ms() as i64,
            )
            .map_err(FailureCode::from)
    })
    .ok_or(FailureCode::UnknownEnvironment)??;
    post_message(env_id, &id, change);
    complete_launch(env_id, &id, launch, true);
    Ok(())
}

pub fn withdraw_message(env_id: &str, id: ThreadId, item: ItemId) -> Result<bool, Failure> {
    let key = drafts::key(env_id, id.as_str());
    if !drafts::draft(&key).is_empty() {
        return Err(FailureCode::DraftOccupied.into());
    }
    let taken = live::with_live(env_id, |l| l.store.pending(&id)?.withdraw(&item))
        .flatten()
        .ok_or(FailureCode::AlreadyResolved)?;
    drafts::replace(key, taken.draft);
    post_message(
        env_id,
        &id,
        ThreadChange {
            list_changed: true,
            edit: Some(s1_client_core::thread::TimelineEdit::Outbox),
            ..Default::default()
        },
    );
    deliver_later(env_id.to_owned(), id);
    Ok(taken.fresh_context)
}

async fn dispatch(
    session: &live::Session,
    env_id: &str,
    request: &MessageDispatchParams,
) -> Result<MessageAccepted, RpcError> {
    let host = capabilities(env_id);
    if !host.result_context
        && request
            .message
            .context
            .as_ref()
            .is_some_and(|ctx| ctx.has_results())
    {
        return Err(ErrorCode::ResultContextUnsupported.into());
    }
    if request.transition.is_some() && !(host.model_transition && host.reliable_dispatch) {
        return Err(ErrorCode::ProtocolMismatch.into());
    }
    if host.reliable_dispatch {
        session.request_resilient::<MessageDispatch>(request).await
    } else {
        session.request::<MessageSend>(&request.message).await
    }
}

pub fn deliver_later(env_id: String, id: ThreadId) {
    background::run(async move {
        if let Err(failure) = deliver_messages(&env_id, &id).await {
            topics::post_delivery_failure(&env_id, &id, failed(failure));
        }
    });
}

pub fn resume_messages(env_id: &str) {
    let waiting = live::with_live(env_id, |l| l.store.resume()).unwrap_or_default();
    for (id, change) in waiting {
        post_message(env_id, &id, change);
        deliver_later(env_id.to_owned(), id);
    }
}

pub fn retry_message(env_id: &str, id: ThreadId, item: ItemId) -> Result<(), Failure> {
    rpc::enabled(env_id)?;
    let files = live::with_live(env_id, |l| {
        let pending = l.store.pending(&id)?.item(&item, uploads::held)?;
        Some(pending.attachments.to_vec())
    })
    .flatten()
    .ok_or(FailureCode::AlreadyResolved)?;
    uploads::commit(&files)?;
    let change = live::with_live(env_id, |l| l.store.retry(&id, &item))
        .flatten()
        .ok_or(FailureCode::AlreadyResolved)?;
    post_message(env_id, &id, change);
    uploads::start(env_id);
    deliver_later(env_id.to_owned(), id);
    Ok(())
}

async fn deliver_messages(env_id: &str, id: &ThreadId) -> Result<(), Failure> {
    loop {
        let Ok(session) = rpc::session(env_id) else {
            return Ok(());
        };
        let next = live::with_live(env_id, |l| {
            let (request, change) = l.store.next_delivery(id, uploads::held)?;
            Some((l.generation, request, change))
        })
        .flatten();
        let Some((generation, request, change)) = next else {
            return Ok(());
        };
        post_message(env_id, id, change);
        let result = dispatch(&session, env_id, &request).await;
        let settled = live::with_live(env_id, |l| {
            if l.generation != generation {
                return None;
            }
            let outbox = l.store.pending(id)?;
            outbox.settle(&request.message.client_msg_id, result.as_ref().map(|_| ()))
        })
        .flatten();
        let Some(change) = settled else {
            return Ok(());
        };
        post_message(env_id, id, change);
        topics::post_drafts();
        let Err(error) = result else {
            continue;
        };
        if resend_files(env_id, id, &request, &error) || error.code == ErrorCode::Disconnected {
            return Ok(());
        }
        if error.code == ErrorCode::NotFound {
            forget_unlisted(env_id, id);
        }
        return Err(error.into());
    }
}

fn forget_unlisted(env_id: &str, id: &ThreadId) {
    if let Some(Some(change)) = live::with_live(env_id, |l| l.store.forget_unlisted(id)) {
        topics::publish(env_id, &change);
        topics::post_drafts();
        uploads::sweep();
    }
}

fn resend_files(
    env_id: &str,
    id: &ThreadId,
    request: &MessageDispatchParams,
    error: &RpcError,
) -> bool {
    let gone = error.code == ErrorCode::AttachmentRejected
        && error
            .params
            .get("reason")
            .and_then(|reason| reason.as_str())
            == Some(AttachmentRejection::Unavailable.as_str());
    if !gone || !uploads::recover(&request.message.attachments) {
        return false;
    }
    let change = live::with_live(env_id, |l| {
        Some(l.store.pending(id)?.requeue(&request.message.client_msg_id))
    });
    if let Some(Some(change)) = change {
        post_message(env_id, id, change);
    }
    uploads::start(env_id);
    true
}

pub async fn daemon_info(env_id: &str) -> Option<DaemonInfoView> {
    let info = rpc::call::<DaemonInfoGet>(env_id, &Empty {}).await.ok()?;
    Some(env::daemon_info(&info))
}

pub async fn restart_daemon(env_id: &str) -> ActionResult {
    match rpc::call::<DaemonRestart>(env_id, &Empty {}).await {
        Ok(_) => ActionResult::ok(),
        Err(failure) => failed(failure),
    }
}

#[cfg(test)]
mod tests {
    use futures::task::LocalSpawnExt;
    use s1_client_core::net::channel;
    use s1_client_core::{ClientStore, Link, OfflineReason};
    use s1_protocol::attachment::{Attachment, AttachmentKind};
    use s1_protocol::event::ThreadEvent;
    use s1_protocol::item::{Item, ItemBody};
    use s1_protocol::rpc::EventFrame;
    use s1_protocol::{ErrorCode, RpcError};

    use super::*;
    use crate::codes::Delivery;
    use crate::state::STATE;

    struct Host {
        env: &'static str,
        thread: ThreadId,
        inbox: Option<s1_client_core::net::SessionInbox>,
    }

    impl Host {
        fn new(env: &'static str, link: Link) -> Self {
            let (handle, inbox) = channel();
            let live = live::Live {
                remote: None,
                generation: 0,
                store: ClientStore::default(),
                link,
                session: Some(live::Session::Network(handle)),
            };
            crate::state::replace(env, live);
            Self {
                env,
                thread: ThreadId::from_raw("thr_1"),
                inbox: Some(inbox),
            }
        }

        fn send(&self, text: &str) -> ItemId {
            let options = MessageOptions::default();
            stage_text(self.env, self.thread.clone(), text.into(), options)
                .unwrap_or_else(|failure| panic!("{:?}", failure.code));
            live::with_live(self.env, |l| {
                l.store.outbox(&self.thread).ids().last().cloned()
            })
            .flatten()
            .unwrap()
        }

        fn delivery(&self, item: &ItemId) -> Option<Delivery> {
            topics::item_view(self.env, &self.thread, item)?.delivery
        }

        fn item(&self, id: &ItemId) -> Item {
            live::with_live(self.env, |l| {
                let pending = l.store.outbox(&self.thread).item(id, uploads::held)?;
                Some(pending.item.clone())
            })
            .flatten()
            .unwrap()
        }
    }

    impl Drop for Host {
        fn drop(&mut self) {
            STATE.with_borrow_mut(|s| s.slots.remove(self.env));
        }
    }

    #[test]
    fn unsupported_host_leaves_the_snapshot_in_the_original_draft() {
        let host = Host::new("older-host", Link::Online);
        let key = drafts::key(host.env, host.thread.as_str());
        let snapshot = serde_json::json!({
            "kind":"result", "version":1, "contextId":"", "itemId":"itm_1",
            "format":"code", "label":"Example", "text":"visible"
        });
        let link = drafts::add_context(key.clone(), &snapshot.to_string()).unwrap();
        let error = stage_message(
            host.env,
            host.thread.clone(),
            link.clone(),
            MessageOptions::default(),
        )
        .unwrap_err();
        assert_eq!(error.code, FailureCode::ResultContextUnsupported);
        assert_eq!(drafts::contexts(&key)[0].excerpt, "visible");
        assert_eq!(
            launch_draft(host.env, key.clone(), "side".into())
                .unwrap_err()
                .code,
            error.code
        );
        assert_eq!(drafts::text(&key).trim(), link);
        assert!(live::with_live(host.env, |l| l.store.outbox(&host.thread).is_empty()).unwrap());
        drafts::forget(host.env);
    }

    #[test]
    fn a_message_is_taken_while_its_host_is_away_and_leaves_once_it_is_back() {
        let away = Link::Offline(OfflineReason::Disconnected);
        let host = Host::new("away", away);
        let item = host.send("hi");
        background::run_queued();
        assert_eq!(host.delivery(&item), Some(Delivery::Waiting));
        live::with_live(host.env, |l| l.link = Link::Online);
        resume_messages(host.env);
        background::run_queued();
        assert_eq!(host.delivery(&item), Some(Delivery::Sending));
    }

    #[test]
    fn a_message_written_for_settings_that_got_lost_stays_here_and_says_why() {
        let mut host = Host::new("lost-settings", Link::Online);
        let snapshot = serde_json::json!({
            "env_seq": 1, "projects": [], "permissions": [], "agents": [],
            "threads": [{
                "thread_id": "thr_1", "project_id": "prj_1", "title": "Chat", "agent_id": "fake",
                "permission_mode": "approval-required", "status": "idle", "last_seq": 1,
                "created_at": 0, "updated_at": 1
            }]
        });
        live::with_live(host.env, |l| {
            l.store.reset_env(serde_json::from_value(snapshot).unwrap());
        });
        let mut pool = futures::executor::LocalPool::new();
        let (env, params) = (host.env, thread_patch("thr_1".into()));
        let params = ThreadUpdateParams {
            effort: Some("high".into()),
            ..params
        };
        let change = async move { edit_thread(env, &params).await.is_err() };
        let change = pool.spawner().spawn_local_with_handle(change).unwrap();
        pool.run_until_stalled();
        let item = host.send("hi");
        assert_eq!(host.delivery(&item), Some(Delivery::Waiting));
        drop(host.inbox.take());
        assert!(pool.run_until(change));
        let view = topics::item_view(host.env, &host.thread, &item).unwrap();
        assert_eq!(view.delivery, Some(Delivery::Rejected));
        assert_eq!(view.failure, Some(FailureCode::ThreadChanged));
        assert_eq!(view.failure_detail.as_deref(), Some("settings"));
    }

    #[test]
    fn a_late_echo_sends_the_message_that_waited_behind_it() {
        let host = Host::new("late-echo", Link::Online);
        let (first, second) = (host.send("first"), host.send("second"));
        background::run_queued();
        let echo = host.item(&first);
        let lost = RpcError::new(ErrorCode::Disconnected);
        live::with_live(host.env, |l| {
            let key = first.as_str().trim_start_matches("local/");
            l.store.outbox(&host.thread).settle(&key.into(), Err(&lost))
        });
        assert_eq!(host.delivery(&first), Some(Delivery::Unconfirmed));
        assert_eq!(host.delivery(&second), Some(Delivery::Waiting));
        let event = ThreadEvent::UserMsg { item: echo };
        let frame = EventFrame::thread(host.thread.clone(), 1, &event);
        let change = live::with_live(host.env, |l| l.store.apply_frame(&frame)).unwrap();
        topics::publish(host.env, &change);
        background::run_queued();
        assert_eq!(host.delivery(&second), Some(Delivery::Sending));
    }

    #[test]
    fn a_side_question_takes_its_files_and_leaves_the_command_behind() {
        let host = Host::new("side-question", Link::Online);
        let key = drafts::key(host.env, "parent");
        drafts::set_text(key.clone(), "/side What is this?".into());
        let shot = Attachment {
            id: "stored".into(),
            name: "shot.png".into(),
            mime_type: "image/png".into(),
            size_bytes: 8,
            kind: AttachmentKind::Image,
            source: None,
        };
        drafts::add_attachment(key.clone(), shot).unwrap();
        launch_draft(host.env, key.clone(), "side-1".into()).unwrap_or_else(|_| panic!());
        assert!(drafts::draft(&key).is_empty());
        let (text, title) = ("What is this?".to_owned(), "What is this?".to_owned());
        stage_initial(host.env, host.thread.clone(), "side-1", text, title, None)
            .unwrap_or_else(|_| panic!());
        background::run_queued();
        let item = live::with_live(host.env, |l| {
            l.store.outbox(&host.thread).ids().last().cloned()
        });
        let ItemBody::UserMsg {
            text, attachments, ..
        } = host.item(&item.flatten().unwrap()).body
        else {
            panic!("expected a user message");
        };
        assert_eq!(text, "What is this?");
        assert_eq!(attachments[0].name, "shot.png");
        assert!(drafts::launched("side-1").is_none());
    }

    fn failure(code: ErrorCode) -> Failure {
        RpcError::new(code)
            .with("detail", "fatal: no such ref")
            .into()
    }

    #[test]
    fn worktree_and_scratch_failures_carry_their_detail() {
        let fetch = failed(failure(ErrorCode::WorktreeFetchFailed));
        assert_eq!(fetch.code, Some(FailureCode::WorktreeFetchFailed));
        assert_eq!(fetch.detail.as_deref(), Some("fatal: no such ref"));
        let create = done::<()>(Err(failure(ErrorCode::WorktreeCreateFailed)));
        assert_eq!(create.detail.as_deref(), Some("fatal: no such ref"));
        assert_eq!(failed(failure(ErrorCode::Internal)).detail, None);
        let plain = done_without_detail::<()>(Err(failure(ErrorCode::WorktreeFetchFailed)));
        assert_eq!(plain.code, Some(FailureCode::WorktreeFetchFailed));
        assert_eq!(plain.detail, None);
        let scratch = failed(
            RpcError::new(ErrorCode::ScratchInsideCheckout)
                .with("repository", "/Users/me")
                .into(),
        );
        assert_eq!(scratch.code, Some(FailureCode::ScratchInsideCheckout));
        assert_eq!(scratch.detail.as_deref(), Some("/Users/me"));
    }

    #[test]
    fn created_results_carry_the_new_id() {
        let created = created(Ok("thr_1".into()));
        assert!(created.ok);
        assert_eq!(created.id.as_deref(), Some("thr_1"));
        assert_eq!(done(Ok(())), ActionResult::ok());
    }
}
