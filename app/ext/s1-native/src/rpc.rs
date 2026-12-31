use s1_protocol::ids::{ProjectId, ThreadId};
use s1_protocol::ops::{ProjectRef, ThreadRef};
use s1_protocol::{Op, RpcError};
use serde_json::{Map, Value};

use crate::codes::FailureCode;
use crate::live::{self, Session};
use crate::state::known;

pub struct Failure {
    pub code: FailureCode,
    params: Map<String, Value>,
}

impl Failure {
    pub fn text(&self, key: &str) -> Option<&str> {
        self.params.get(key).and_then(Value::as_str)
    }

    pub fn retry_at(&self) -> Option<f64> {
        self.params.get("retry_at")?.as_f64()
    }

    pub fn number(&self, key: &str) -> Option<u32> {
        u32::try_from(self.params.get(key)?.as_u64()?).ok()
    }
}

impl From<FailureCode> for Failure {
    fn from(code: FailureCode) -> Self {
        Self {
            code,
            params: Map::new(),
        }
    }
}

impl From<RpcError> for Failure {
    fn from(error: RpcError) -> Self {
        Self {
            code: error.code.into(),
            params: error.params,
        }
    }
}

pub trait Fallible {
    fn failed(failure: Failure) -> Self;
}

macro_rules! fallible {
    ($($view:ty),+ $(,)?) => {
        $(impl $crate::rpc::Fallible for $view {
            fn failed(failure: $crate::rpc::Failure) -> Self {
                Self {
                    error: Some(failure.code),
                    ..Self::default()
                }
            }
        })+
    };
}

pub(crate) use fallible;

pub fn thread_ref(thread_id: String) -> ThreadRef {
    ThreadRef {
        thread_id: ThreadId::from_raw(thread_id),
    }
}

pub fn project_ref(project_id: String) -> ProjectRef {
    ProjectRef {
        project_id: ProjectId::from_raw(project_id),
    }
}

pub fn environment(env_id: &str) -> Result<(), Failure> {
    if known(env_id) {
        Ok(())
    } else {
        Err(FailureCode::UnknownEnvironment.into())
    }
}

pub fn enabled(env_id: &str) -> Result<(), Failure> {
    environment(env_id)?;
    if live::with_live(env_id, |live| live.enabled()) == Some(true) {
        Ok(())
    } else {
        Err(FailureCode::Disconnected.into())
    }
}

pub fn session(env_id: &str) -> Result<Session, Failure> {
    environment(env_id)?;
    if env_id != crate::state::LOCAL
        && !live::with_live(env_id, |l| l.link == s1_client_core::Link::Online).unwrap_or(false)
    {
        return Err(FailureCode::Disconnected.into());
    }
    live::session(env_id).ok_or_else(|| FailureCode::Disconnected.into())
}

pub fn returning_session(env_id: &str) -> Result<Session, Failure> {
    environment(env_id)?;
    live::with_live(env_id, |live| {
        live.session.clone().filter(|_| live.returning())
    })
    .flatten()
    .ok_or_else(|| FailureCode::Disconnected.into())
}

pub async fn call<O: Op>(env_id: &str, params: &O::Params) -> Result<O::Output, Failure> {
    Ok(session(env_id)?.request::<O>(params).await?)
}

pub async fn read<O: Op, V: Fallible>(
    env_id: &str,
    params: &O::Params,
    view: impl FnOnce(O::Output) -> V,
) -> V {
    match call::<O>(env_id, params).await {
        Ok(output) => view(output),
        Err(failure) => V::failed(failure),
    }
}
