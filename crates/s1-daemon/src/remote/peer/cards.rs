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

fn active(peers: &Peers, id: &str, now: i64) -> Result<Option<Outcome>, Failure> {
    Ok(peers
        .load(id)?
        .filter(|link| link.summary.expires_at > now && link.summary.status != Status::Expired)
        .map(|stored| Outcome::Linked {
            environment_id: stored.summary.environment_id,
            label: stored.summary.label,
            access: stored.summary.access,
        }))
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
        } => Some(format!(
            "The user linked a machine with {access} access. Use environmentId {environment_id} to work there."
        )),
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
    let _guard = cx.engine.reserve_request(id.as_str()).await;
    let now = cx.engine.clock().now_ms();
    let environment_id = args.environment_id.map(Text::into_string);
    if environment_id.as_ref().is_some_and(|env| {
        env == &origin.identity.id.to_string() || env == crate::mcp::LOCAL_ENVIRONMENT
    }) {
        return Err(ToolError::invalid("Choose another machine."));
    }
    let already = environment_id
        .as_deref()
        .map(|target| active(&origin.peers, target, now))
        .transpose()
        .map_err(|_| ToolError::invalid("The linked machine id is invalid."))?
        .flatten();
    if let Some(mut item) = cx.store().item(thread, &id)? {
        if item.status == ItemStatus::Pending
            && let Some(linked) = already
            && matches!(&item.body,ItemBody::LinkRequest{request} if request.environment_id==environment_id)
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
    let mut item = Item::new(
        run.turn_id,
        ItemStatus::Pending,
        ItemBody::LinkRequest {
            request: Box::new(LinkRequest {
                environment_id,
                hint: args.hint.map(Text::into_string),
                reason: args.reason.map(Text::into_string),
                url,
                requested_access: args.requested_access,
                outcome: Outcome::Pending,
            }),
        },
        now,
    );
    item.item_id = id;
    let answer = result(&item)?;
    let (seq, event) = cx.store().save_request_card(thread, item, None)?;
    cx.engine.hub().publish_thread(thread, seq, &event);
    Ok(answer)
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
