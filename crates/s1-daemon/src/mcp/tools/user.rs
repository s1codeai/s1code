use std::collections::{BTreeMap, BTreeSet};
use std::time::Duration;

use s1_protocol::ids::ItemId;
use s1_protocol::item::{ItemBody, SecretDelivery, SecretField, SecretStatus};
use serde::{Deserialize, Serialize};

use super::{Context, active_run};
use crate::mcp::args::{Name, RequestKey};
use crate::mcp::error::{FailureCode, ToolError, ToolResult};
use crate::runtime::RuntimeHandle;
use crate::secrets::Delivered;

const SEND_TO_USER_MAX_LENGTH: usize = 4_000;
const SHOWN: &str = "Shown to the user. Don't repeat it.";
const DEFAULT_TIMEOUT: Duration = Duration::from_secs(10 * 60);
const MIN_TIMEOUT_MS: u64 = 1_000;
const MAX_TIMEOUT_MS: u64 = 60 * 60 * 1_000;
const CLOSE_WAIT: Duration = Duration::from_secs(5);
const MAX_FIELDS: usize = 8;
const FIELD_NAME_MAX: usize = 32;
const NOT_ACTIVE: &str =
    "Asking for a secret requires an active run owned by this MCP provider session.";

#[derive(Debug, Deserialize)]
pub struct SendToUserArgs {
    message: String,
}

#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct SentToUser {
    sent_message: String,
    message: &'static str,
}

pub async fn send_to_user(cx: &Context<'_>, args: SendToUserArgs) -> ToolResult<SentToUser> {
    let length = args.message.encode_utf16().count();
    if length == 0 || length > SEND_TO_USER_MAX_LENGTH {
        return Err(ToolError::invalid(format!(
            "message must be 1 to {SEND_TO_USER_MAX_LENGTH} characters long."
        )));
    }
    let caller = cx.caller()?;
    cx.engine
        .runtime(&caller.thread_id)
        .show(ItemBody::SentMessage {
            text: args.message.clone(),
        })
        .await
        .map_err(|_| {
            ToolError::new(
                FailureCode::ParentNotActive,
                "The calling provider no longer owns an active thread run.",
            )
        })?;
    Ok(SentToUser {
        sent_message: args.message,
        message: SHOWN,
    })
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "camelCase")]
enum Delivery {
    SecretRef,
    File,
}

#[derive(Debug, Deserialize)]
struct FieldArgs {
    name: Name,
    label: Name,
    placeholder: Option<Name>,
    secret: Option<bool>,
    optional: Option<bool>,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct RequestSecretArgs {
    label: Name,
    reason: Name,
    url: Option<Name>,
    placeholder: Option<Name>,
    delivery: Option<Delivery>,
    fields: Option<Vec<FieldArgs>>,
    value: Option<String>,
    timeout_ms: Option<u64>,
    client_request_id: Option<RequestKey>,
}

#[derive(Debug, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum Saved {
    Saved,
}

#[derive(Debug, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Unsaved {
    Declined,
    Cancelled,
    TimedOut,
}

impl Unsaved {
    pub fn note(&self) -> &'static str {
        match self {
            Self::Declined => {
                "The user declined. Don't ask for it in chat or another way; say what's blocked and go on without it."
            }
            Self::Cancelled => {
                "The card closed with the run. Ask again with a new clientRequestId only if the secret is still needed."
            }
            Self::TimedOut => {
                "No answer in time. Don't ask in chat; ask again with a new clientRequestId only if it is still needed."
            }
        }
    }
}

#[derive(Debug, Serialize)]
#[serde(untagged)]
pub enum RequestSecretResult {
    Ref {
        status: Saved,
        #[serde(rename = "secretRef")]
        secret_ref: String,
    },
    File {
        status: Saved,
        file: String,
    },
    Files {
        status: Saved,
        files: BTreeMap<String, String>,
    },
    Unsaved {
        status: Unsaved,
        note: &'static str,
    },
}

impl RequestSecretResult {
    fn unsaved(status: Unsaved) -> Self {
        Self::Unsaved {
            note: status.note(),
            status,
        }
    }

    fn delivered(delivered: Delivered) -> Self {
        let text = |path: std::path::PathBuf| path.to_string_lossy().into_owned();
        match delivered {
            Delivered::File(file) => Self::File {
                status: Saved::Saved,
                file: text(file),
            },
            Delivered::Files(files) => Self::Files {
                status: Saved::Saved,
                files: files
                    .into_iter()
                    .map(|(name, path)| (name, text(path)))
                    .collect(),
            },
        }
    }
}

impl RequestSecretArgs {
    fn validate(&self) -> ToolResult<Option<Vec<SecretField>>> {
        if self.url.as_deref().is_some_and(|url| !is_page_url(url)) {
            return Err(ToolError::invalid("url must be an http(s) URL."));
        }
        if self.value.as_deref() == Some("") {
            return Err(ToolError::invalid("value must be a non-empty string."));
        }
        if self
            .timeout_ms
            .is_some_and(|ms| !(MIN_TIMEOUT_MS..=MAX_TIMEOUT_MS).contains(&ms))
        {
            return Err(ToolError::invalid(format!(
                "timeoutMs must be between {MIN_TIMEOUT_MS} and {MAX_TIMEOUT_MS}."
            )));
        }
        let Some(fields) = &self.fields else {
            return Ok(None);
        };
        if fields.is_empty() || fields.len() > MAX_FIELDS {
            return Err(ToolError::invalid(format!(
                "fields must hold 1 to {MAX_FIELDS} entries."
            )));
        }
        if let Some(field) = fields.iter().find(|field| !is_field_name(&field.name)) {
            return Err(ToolError::invalid(format!(
                "Field name \"{}\" must start with a letter and hold up to {FIELD_NAME_MAX} letters, digits or underscores.",
                field.name.as_str()
            )));
        }
        let names: BTreeSet<&str> = fields.iter().map(|field| field.name.as_str()).collect();
        if names.len() != fields.len() {
            return Err(ToolError::invalid("Field names must be unique."));
        }
        if self.value.is_some() || self.delivery == Some(Delivery::SecretRef) {
            return Err(ToolError::invalid(
                "`fields` values are saved as files. Leave out `value` and `delivery: \"secretRef\"`.",
            ));
        }
        Ok(Some(
            fields
                .iter()
                .map(|field| SecretField {
                    name: field.name.as_str().to_owned(),
                    label: field.label.as_str().to_owned(),
                    placeholder: field.placeholder.as_deref().map(str::to_owned),
                    secret: field.secret,
                    optional: field.optional,
                })
                .collect(),
        ))
    }
}

fn is_page_url(value: &str) -> bool {
    url::Url::parse(value).is_ok_and(|url| {
        matches!(url.scheme(), "http" | "https") && url.host_str().is_some_and(|h| !h.is_empty())
    })
}

fn is_field_name(name: &str) -> bool {
    let mut chars = name.chars();
    chars
        .next()
        .is_some_and(|first| first.is_ascii_alphabetic())
        && name.len() <= FIELD_NAME_MAX
        && chars.all(|c| c.is_ascii_alphanumeric() || c == '_')
}

struct CloseOnDrop {
    runtime: RuntimeHandle,
    item_id: ItemId,
    armed: bool,
}

impl Drop for CloseOnDrop {
    fn drop(&mut self) {
        if self.armed {
            self.runtime.close_secret(self.item_id.clone());
        }
    }
}

pub async fn request_secret(
    cx: &Context<'_>,
    args: RequestSecretArgs,
) -> ToolResult<RequestSecretResult> {
    let fields = args.validate()?;
    let caller = cx
        .live_caller()
        .map_err(|_| ToolError::new(FailureCode::ParentNotActive, NOT_ACTIVE))?;
    let thread = caller.thread_id;
    let secrets = &cx.engine.mcp().secrets;
    let key = RequestKey::or_random(args.client_request_id.as_ref());
    if let Some(value) = &args.value {
        if args.delivery == Some(Delivery::SecretRef) {
            return Err(ToolError::invalid(
                "A pasted `value` is saved as a file. Leave out `delivery: \"secretRef\"`.",
            ));
        }
        let file = secrets
            .save_pasted(&thread, &cx.scope.provider_session_id, &key, value)
            .map_err(|failure| ToolError::refused(failure.message()))?;
        return Ok(RequestSecretResult::delivered(Delivered::File(file)));
    }
    let run = active_run(cx.store(), &thread)?
        .ok_or_else(|| ToolError::new(FailureCode::ParentNotActive, NOT_ACTIVE))?;
    let item_id = secrets.card_id(&thread, &format!("{}:{key}", run.turn_id));
    let file_delivery = fields.is_some() || args.delivery == Some(Delivery::File);
    let body = ItemBody::SecretRequest {
        label: args.label.into_string(),
        reason: args.reason.into_string(),
        url: args.url.map(Name::into_string),
        placeholder: args.placeholder.map(Name::into_string),
        delivery: file_delivery.then_some(SecretDelivery::File),
        fields: fields.clone(),
        secret_status: SecretStatus::Pending,
    };
    let mut status = secrets.open(&item_id);
    let runtime = cx.engine.runtime(&thread);
    runtime
        .open_secret(item_id.clone(), body)
        .await
        .map_err(|_| ToolError::new(FailureCode::ParentNotActive, NOT_ACTIVE))?;
    let mut guard = CloseOnDrop {
        runtime: runtime.clone(),
        item_id: item_id.clone(),
        armed: true,
    };
    let timeout = args
        .timeout_ms
        .map_or(DEFAULT_TIMEOUT, Duration::from_millis);
    let answered = tokio::time::timeout(
        timeout,
        status.wait_for(|status| *status != SecretStatus::Pending),
    )
    .await
    .ok()
    .map(|status| status.map_or(SecretStatus::Cancelled, |status| *status));
    guard.armed = false;
    let outcome = match answered {
        Some(status) => Ok(status),
        None => {
            runtime.close_secret(item_id.clone());
            let closed = tokio::time::timeout(
                CLOSE_WAIT,
                status.wait_for(|status| *status != SecretStatus::Pending),
            )
            .await
            .ok()
            .and_then(Result::ok)
            .map(|status| *status);
            match closed {
                Some(SecretStatus::Saved) => Ok(SecretStatus::Saved),
                Some(SecretStatus::Declined) => Ok(SecretStatus::Declined),
                Some(SecretStatus::Pending | SecretStatus::Cancelled) | None => {
                    Err(Unsaved::TimedOut)
                }
            }
        }
    };
    match outcome {
        Ok(SecretStatus::Saved) if file_delivery => secrets
            .deliver(&thread, &item_id, fields.as_deref())
            .map(RequestSecretResult::delivered)
            .map_err(|failure| ToolError::refused(failure.message())),
        Ok(SecretStatus::Saved) => secrets
            .saved_ref(&thread, &item_id)
            .map(|secret_ref| RequestSecretResult::Ref {
                status: Saved::Saved,
                secret_ref,
            })
            .ok_or_else(|| {
                ToolError::refused(
                    "The user saved the secret, but it could not be read. Ask again with a new clientRequestId.",
                )
            }),
        Ok(SecretStatus::Declined) => Ok(RequestSecretResult::unsaved(Unsaved::Declined)),
        Ok(SecretStatus::Cancelled | SecretStatus::Pending) => {
            Ok(RequestSecretResult::unsaved(Unsaved::Cancelled))
        }
        Err(unsaved) => Ok(RequestSecretResult::unsaved(unsaved)),
    }
}
