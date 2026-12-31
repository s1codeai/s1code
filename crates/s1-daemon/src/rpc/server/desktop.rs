use s1_protocol::{
    ErrorCode, Op, Request, RpcError,
    ops::{
        DesktopUpdateCommit, DesktopUpdatePrepare, DesktopUpdateRegister, DesktopUpdateReport,
        Empty,
    },
};

use super::{AfterWrite, Client, Principal, response};

pub(crate) const OPS: &[&str] = &[
    DesktopUpdateRegister::NAME,
    DesktopUpdateReport::NAME,
    DesktopUpdatePrepare::NAME,
    DesktopUpdateCommit::NAME,
];

impl Client {
    pub(super) async fn desktop_update(&mut self, request: Request) {
        let result = self.desktop_update_result(&request);
        let result = match result {
            Ok(Some(action)) => {
                let reply = response(&request.id, Ok(serde_json::json!(Empty {})));
                if self.handoffs.try_send((reply, action)).is_err() {
                    self.lagged.notify_one();
                }
                return;
            }
            Ok(None) => Ok(serde_json::json!(Empty {})),
            Err(error) => Err(error),
        };
        self.reply(&request.id, result).await;
    }

    fn desktop_update_result(&mut self, request: &Request) -> Result<Option<AfterWrite>, RpcError> {
        if self.principal == Principal::DebugWeb {
            return Err(ErrorCode::LocalOwnerRequired.into());
        }
        match request.op.as_str() {
            DesktopUpdateRegister::NAME if self.principal == Principal::LocalOwner => {
                let owner = self.desktop_owner.unwrap_or_else(uuid::Uuid::new_v4);
                self.engine
                    .register_desktop_update(owner, request.params::<DesktopUpdateRegister>()?)?;
                self.desktop_owner = Some(owner);
            }
            DesktopUpdateReport::NAME if self.principal == Principal::LocalOwner => {
                let owner = self.desktop_owner.ok_or(ErrorCode::LocalOwnerRequired)?;
                self.engine
                    .report_desktop_update(owner, request.params::<DesktopUpdateReport>()?)?;
            }
            DesktopUpdateRegister::NAME | DesktopUpdateReport::NAME => {
                return Err(ErrorCode::LocalOwnerRequired.into());
            }
            DesktopUpdateCommit::NAME => {
                let id = request.params::<DesktopUpdateCommit>()?;
                self.engine.desktop_update_ready(&id)?;
                return Ok(Some(AfterWrite::Desktop(id)));
            }
            _unknown => return Err(ErrorCode::UnknownOp.into()),
        }
        Ok(None)
    }

    pub(super) async fn prepare_desktop_update(&self, request: Request) {
        let result = request.params::<DesktopUpdatePrepare>().and_then(|target| {
            if self.principal == Principal::DebugWeb {
                return Err(ErrorCode::LocalOwnerRequired.into());
            }
            let id = self.engine.prepare_desktop_update(target)?;
            serde_json::to_value(id).map_err(RpcError::internal)
        });
        self.reply(&request.id, result).await;
    }
}
