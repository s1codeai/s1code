use base64::{Engine as _, engine::general_purpose::URL_SAFE_NO_PAD};
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};

use crate::pull_request::panel::PullRequestPanel;
use crate::{Op, Request, RpcError};

pub type Validator<T> = fn(&mut T) -> Result<String, RpcError>;

pub struct Check<T> {
    validate: Validator<T>,
    previous: String,
}

#[derive(Debug, Serialize, Deserialize)]
pub struct Params<P> {
    #[serde(flatten)]
    pub read: P,
    pub if_none_match: String,
}

#[derive(Debug, Serialize, Deserialize)]
#[serde(untagged)]
pub enum Reply<T> {
    Unchanged { not_modified: String },
    Fresh { etag: String, body: T },
    Legacy(T),
}

pub struct Conditional<O>(std::marker::PhantomData<O>);

impl<O: Op> Op for Conditional<O> {
    const NAME: &'static str = O::NAME;
    type Params = Params<O::Params>;
    type Output = Reply<O::Output>;
}

type Read<O> = (<O as Op>::Params, Option<Check<<O as Op>::Output>>);

pub fn params<O: Op>(request: &Request) -> Result<Read<O>, RpcError> {
    if let Some(validate) = O::VALIDATOR
        && request.params.get("if_none_match").is_some()
    {
        let Params {
            read,
            if_none_match,
        } = request.params::<Conditional<O>>()?;
        Ok((
            read,
            Some(Check {
                validate,
                previous: if_none_match,
            }),
        ))
    } else {
        Ok((request.params::<O>()?, None))
    }
}

pub fn digest(input: &impl Serialize) -> Result<String, RpcError> {
    let mut hash = Sha256::new();
    serde_json::to_writer(&mut hash, input).map_err(RpcError::internal)?;
    Ok(URL_SAFE_NO_PAD.encode(hash.finalize()))
}

pub(crate) fn content<T: Serialize>(body: &mut T) -> Result<String, RpcError> {
    digest(body)
}

pub(crate) fn panel<T: AsMut<PullRequestPanel>>(body: &mut T) -> Result<String, RpcError> {
    let panel = body.as_mut();
    let observed = std::mem::take(&mut panel.snapshot.synced_at);
    let tag = digest(panel);
    panel.snapshot.synced_at = observed;
    tag
}

impl<T> Check<T> {
    pub fn apply(self, mut body: T) -> Result<Reply<T>, RpcError> {
        let etag = (self.validate)(&mut body)?;
        Ok(if etag == self.previous {
            Reply::Unchanged { not_modified: etag }
        } else {
            Reply::Fresh { etag, body }
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::ops::{
        ForgePullRequestGet, PullRequestPanelGet, ThreadUpdate, WorkspaceFileContent,
        WorkspaceFileParams, WorkspaceFileRead,
    };
    use serde_json::json;

    #[test]
    fn old_readers_and_hosts_keep_the_unwrapped_wire_format() {
        let read = WorkspaceFileParams {
            path: "src/lib.rs".into(),
            thread_id: crate::ThreadId::from_raw("thread"),
        };
        let original = Request::new::<WorkspaceFileRead>("a", &read).unwrap();
        assert!(params::<WorkspaceFileRead>(&original).unwrap().1.is_none());
        let checked = Request::new::<Conditional<WorkspaceFileRead>>(
            "a",
            &Params {
                read: read.clone(),
                if_none_match: "previous".into(),
            },
        )
        .unwrap();
        assert_eq!(checked.params::<WorkspaceFileRead>().unwrap(), read);
        assert_eq!(params::<WorkspaceFileRead>(&checked).unwrap().0, read);
        let plain = json!({"path":"src/lib.rs", "size_bytes":10, "text":"fn f() {}\n"});
        let reply = serde_json::from_value::<Reply<WorkspaceFileContent>>(plain).unwrap();
        assert!(matches!(reply, Reply::Legacy(_)));
        assert!(ThreadUpdate::VALIDATOR.is_none());
    }

    #[test]
    fn pull_request_revalidation_ignores_only_the_observation_time() {
        let mut body: Box<PullRequestPanel> = serde_json::from_value(json!({
            "snapshot":{"state":"open","title":"fix","head_branch":"topic","base_branch":"main","is_draft":false,"synced_at":"first"},
            "merge_methods":[], "can_mark_ready":false, "checks":[], "commits":[], "reviews":[],
            "patch":"@@ -1 +1 @@\n-old\n+new\n", "version":"v1"
        })).unwrap();
        let validate = PullRequestPanelGet::VALIDATOR.unwrap();
        let tag = validate(&mut body).unwrap();
        assert_eq!(body.snapshot.synced_at, "first");
        body.snapshot.synced_at = "later".into();
        let list = ForgePullRequestGet::VALIDATOR.unwrap();
        assert_eq!(list(&mut body).unwrap(), tag);
        assert_eq!(body.snapshot.synced_at, "later");
        let invalidates = |change: fn(&mut PullRequestPanel)| {
            let mut next = body.clone();
            change(&mut next);
            assert_ne!(validate(&mut next).unwrap(), tag);
        };
        invalidates(|panel| panel.patch = Some("different".into()));
        invalidates(|panel| panel.can_mark_ready = true);
        invalidates(|panel| panel.version = Some("v2".into()));
        invalidates(|panel| panel.snapshot.title = "new title".into());
        invalidates(|panel| panel.snapshot.is_draft = true);
        invalidates(|panel| panel.checks_complete = Some(false));
    }
}
