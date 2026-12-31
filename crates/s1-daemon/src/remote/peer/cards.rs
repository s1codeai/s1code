use s1_protocol::ids::{ItemId, ThreadId};
use s1_protocol::item::{Item, ItemBody, ItemStatus};
use s1_protocol::peer::{Answer, Decision, LinkRequest, Outcome};
use serde_json::json;

use super::*;
use crate::mcp::{
    args::{RequestKey, Text},
    error::{ToolError, ToolResult},
    tools::{Context, active_run},
};
use crate::store::{Store, StoreError};

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
pub(crate) struct RequestArgs {
    environment_id: Option<Text<256>>,
    hint: Option<Text<256>>,
    url: Option<Text<2048>>,
    reason: Option<Text<1024>>,
    requested_access: Option<Access>,
    client_request_id: Option<RequestKey>,
}

fn usable(link: &Stored, now: i64) -> bool {
    link.summary.expires_at > now && link.summary.status != Status::Expired
}

fn active(peers: &Peers, id: &str, now: i64) -> Result<Option<Outcome>, Failure> {
    let link = peers.load(id)?.filter(|link| usable(link, now));
    Ok(link.map(|link| Outcome::Linked {
        environment_id: link.summary.environment_id,
        label: link.summary.label,
        access: link.summary.access,
    }))
}

fn name_words(name: &str) -> Vec<String> {
    name.to_lowercase()
        .replace(['\'', '’', '的'], " ")
        .split(|c: char| !c.is_alphanumeric())
        .filter(|word| !word.is_empty())
        .map(str::to_owned)
        .collect()
}

fn named(links: &[Stored], hint: &str) -> Option<String> {
    let wanted = name_words(hint);
    if wanted.is_empty() {
        return None;
    }
    let only = |matches: &dyn Fn(&[String]) -> bool| {
        let mut found = links
            .iter()
            .filter(|link| matches(&name_words(&link.summary.label)));
        found.next().filter(|_| found.next().is_none())
    };
    let contains = |all: &[String], part: &[String]| {
        !part.is_empty() && all.windows(part.len()).any(|run| run == part)
    };
    only(&|label| label.concat() == wanted.concat())
        .or_else(|| only(&|label| contains(&wanted, label) || contains(label, &wanted)))
        .map(|link| link.summary.environment_id.clone())
}

fn machine(peers: &Peers, request: &LinkRequest, now: i64) -> Result<Option<String>, Failure> {
    if request.environment_id.is_some() || request.url.is_some() {
        return Ok(request.environment_id.clone());
    }
    let Some(hint) = &request.hint else {
        return Ok(None);
    };
    let (current, ended): (Vec<_>, Vec<_>) = peers
        .stored()?
        .into_iter()
        .partition(|link| usable(link, now));
    Ok(named(&current, hint).or_else(|| named(&ended, hint)))
}

fn same_machine(
    peers: &Peers,
    open: &LinkRequest,
    asked: &LinkRequest,
    now: i64,
) -> Result<bool, Failure> {
    let words = |request: &LinkRequest| request.hint.as_deref().map(name_words);
    Ok(
        match (machine(peers, open, now)?, machine(peers, asked, now)?) {
            (Some(open), Some(asked)) => open == asked,
            (None, None) => open.url == asked.url && words(open) == words(asked),
            (Some(_), None) | (None, Some(_)) => false,
        },
    )
}

fn result(item: &Item) -> ToolResult<Value> {
    let ItemBody::LinkRequest { request } = &item.body else {
        return Err(ToolError::invalid("Expected a link request."));
    };
    Ok(match &request.outcome {
        Outcome::Pending => json!({"status":"pending","turnItemId":item.item_id}),
        outcome => json!(outcome),
    })
}

fn notice(outcome: &Outcome) -> Option<String> {
    match outcome {
        Outcome::Linked {
            environment_id,
            access,
            ..
        } => {
            let next = if access.limit().is_some() {
                format!(
                    "For work there, use delegate_task with target.environmentId {environment_id} and report here. Use s1_thread_handoff only when the user asks to move this conversation."
                )
            } else {
                "This read-only grant allows project and conversation queries. It cannot start tasks or move chats.".into()
            };
            Some(format!(
                "The user linked a machine ({access}). Use environmentId {environment_id} for queries. {next}"
            ))
        }
        Outcome::Declined => Some("The user declined to link a machine.".into()),
        Outcome::Failed { failure } => {
            Some(format!("The machine could not be linked ({failure})."))
        }
        Outcome::Pending | Outcome::Cancelled => None,
    }
}

fn settle(item: &mut Item, outcome: Outcome, at: i64) -> Result<(), StoreError> {
    let ItemBody::LinkRequest { request } = &mut item.body else {
        return Err(StoreError::NotFound("link_request"));
    };
    if request.outcome != Outcome::Pending || item.status != ItemStatus::Pending {
        return Err(StoreError::AlreadyResolved);
    }
    item.status = match outcome {
        Outcome::Pending => return Err(StoreError::ThreadChanged),
        Outcome::Linked { .. } | Outcome::Declined => ItemStatus::Completed,
        Outcome::Failed { .. } => ItemStatus::Failed,
        Outcome::Cancelled => ItemStatus::Cancelled,
    };
    request.outcome = outcome;
    item.updated_at = at;
    Ok(())
}

pub(crate) async fn request(cx: &Context<'_>, args: RequestArgs) -> ToolResult<Value> {
    if args.environment_id.is_some() && args.url.is_some() {
        return Err(ToolError::invalid("Choose either a machine or an address."));
    }
    let url=args.url.map(|raw|client::peer_origin(&raw).ok_or_else(||ToolError::invalid("Only a machine address without credentials, paths or query parameters is accepted."))).transpose()?;
    let caller = cx.live_caller()?;
    let thread = &caller.thread_id;
    let origin = cx
        .engine
        .remote
        .get()
        .ok_or_else(ToolError::linked_environments_off)?;
    let key = RequestKey::or_random(args.client_request_id.as_ref());
    let digest = s1_protocol::remote::token_digest(format!(
        "{thread}\n{}\n{key}",
        cx.scope.provider_session_id
    ));
    let id = ItemId::from_raw(format!("{}link_{digest}", ItemId::PREFIX));
    let _asking = cx
        .engine
        .reserve_request(&format!("link-cards {thread}"))
        .await;
    let now = cx.engine.clock().now_ms();
    let mut request = LinkRequest {
        environment_id: args.environment_id.map(Text::into_string),
        hint: args.hint.map(Text::into_string),
        reason: args.reason.map(Text::into_string),
        url,
        requested_access: args.requested_access,
        outcome: Outcome::Pending,
    };
    if request.environment_id.as_ref().is_some_and(|env| {
        env == &origin.identity.id.to_string() || env == crate::mcp::LOCAL_ENVIRONMENT
    }) {
        return Err(ToolError::invalid("Choose another machine."));
    }
    let peers = &origin.peers;
    let unreadable = |_| ToolError::invalid("The linked machine id is invalid.");
    let target = machine(peers, &request, now).map_err(unreadable)?;
    let already = match &target {
        Some(target) => active(peers, target, now).map_err(unreadable)?,
        None => None,
    };
    if let Some(card) = open_card(cx.store(), peers, thread, &id, &request, now)? {
        let _guard = cx.engine.reserve_request(card.as_str()).await;
        let mut item = cx
            .store()
            .item(thread, &card)?
            .ok_or_else(|| ToolError::refused("The link request is no longer available."))?;
        if item.status == ItemStatus::Pending
            && let Some(linked) = already
            && matches!(&item.body, ItemBody::LinkRequest { request: open } if same_machine(peers, open, &request, now).map_err(unreadable)?)
        {
            settle(&mut item, linked, now)?;
            let (seq, event) = cx.store().save_request_card(thread, item.clone(), None)?;
            cx.engine.hub().publish_thread(thread, seq, &event);
        }
        return result(&item);
    }
    if let Some(linked) = already {
        return Ok(json!(linked));
    }
    let run = active_run(cx.store(), thread)?
        .ok_or_else(|| ToolError::refused("The asking turn has ended."))?;
    request.environment_id = target;
    let mut item = Item::new(
        run.turn_id,
        ItemStatus::Pending,
        ItemBody::LinkRequest {
            request: Box::new(request),
        },
        now,
    );
    item.item_id = id;
    let answer = result(&item)?;
    let (seq, event) = cx.store().save_request_card(thread, item, None)?;
    cx.engine.hub().publish_thread(thread, seq, &event);
    Ok(answer)
}

fn open_card(
    store: &Store,
    peers: &Peers,
    thread: &ThreadId,
    id: &ItemId,
    asked: &LinkRequest,
    now: i64,
) -> ToolResult<Option<ItemId>> {
    if store.item(thread, id)?.is_some() {
        return Ok(Some(id.clone()));
    }
    for item in store.pending_link_cards(thread)? {
        if let ItemBody::LinkRequest { request } = &item.body
            && same_machine(peers, request, asked, now)
                .map_err(|_| ToolError::invalid("The linked machine id is invalid."))?
        {
            return Ok(Some(item.item_id));
        }
    }
    Ok(None)
}

pub(super) async fn answer(engine: &Engine, peers: &Peers, input: Answer) -> Result<(), RpcError> {
    let Answer {
        thread_id: thread,
        item_id,
        decision,
    } = input;
    let _guard = engine.reserve_request(item_id.as_str()).await;
    let (_, _reservation) = engine.reserve_thread(&thread).await?;
    let host = engine.store().thread(&thread)?;
    if host.archived || host.worktree_removed {
        return Err(ErrorCode::InvalidParams.into());
    }
    let mut item = engine
        .store()
        .item(&thread, &item_id)?
        .ok_or(ErrorCode::NotFound)?;
    let now = engine.clock().now_ms();
    let outcome = match decision {
        Decision::Decline => Outcome::Declined,
        Decision::UseExisting { environment_id } => active(peers, &environment_id, now)
            .map_err(|_| ErrorCode::InvalidParams)?
            .unwrap_or(Outcome::Failed {
                failure: Failure::Refused,
            }),
    };
    let wake = notice(&outcome);
    settle(&mut item, outcome, now)?;
    let (seq, event) = engine.store().save_request_card(&thread, item, wake)?;
    engine.hub().publish_thread(&thread, seq, &event);
    engine.notices().status_changed();
    engine.wake(&thread);
    Ok(())
}

pub(crate) fn cancel(
    store: &Store,
    hub: &crate::rpc::hub::Hub,
    thread: &ThreadId,
    at: i64,
) -> Result<(), StoreError> {
    for mut item in store.pending_link_cards(thread)? {
        settle(&mut item, Outcome::Cancelled, at)?;
        match store.save_request_card(thread, item, None) {
            Ok((seq, event)) => hub.publish_thread(thread, seq, &event),
            Err(StoreError::AlreadyResolved) => (),
            Err(error) => return Err(error),
        }
    }
    Ok(())
}
