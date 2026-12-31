use std::collections::HashMap;

use s1_protocol::ids::ClientMsgId;
use s1_protocol::model::ThreadSummary;
use s1_protocol::{ErrorCode, RpcError, ThreadId};

#[derive(Clone, Debug, Default)]
pub struct SideLaunches(HashMap<ThreadId, ClientMsgId>);

#[derive(Debug)]
pub struct SideLaunch {
    pub command: ClientMsgId,
    parent: ThreadId,
    again: bool,
}

impl SideLaunches {
    pub fn begin(&mut self, parent: &ThreadId, fresh: ClientMsgId) -> SideLaunch {
        let open = self.0.remove(parent);
        SideLaunch {
            parent: parent.clone(),
            again: open.is_some(),
            command: open.unwrap_or(fresh),
        }
    }

    pub fn starts_over(
        &mut self,
        launch: SideLaunch,
        result: Result<&ThreadSummary, &RpcError>,
    ) -> bool {
        match result {
            Ok(side) => launch.again && (side.last_seq > 0 || side.archived),
            Err(error) if error.settles(launch.again) => {
                launch.again && matches!(error.code, ErrorCode::NotFound | ErrorCode::AlreadyExists)
            }
            Err(_) => {
                self.0.insert(launch.parent, launch.command);
                false
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn side(last_seq: u64) -> ThreadSummary {
        serde_json::from_value(serde_json::json!({
            "thread_id": "side", "project_id": "project", "title": "", "agent_id": "fake",
            "permission_mode": "approval-required", "status": "idle", "last_seq": last_seq,
            "created_at": 0, "updated_at": 0,
        }))
        .unwrap()
    }

    fn begin(sides: &mut SideLaunches, fresh: &str) -> (SideLaunch, String) {
        let launch = sides.begin(&"parent".into(), ClientMsgId::from_raw(fresh));
        let command = launch.command.to_string();
        (launch, command)
    }

    fn lose(sides: &mut SideLaunches, fresh: &str, code: ErrorCode) -> String {
        let (launch, command) = begin(sides, fresh);
        assert!(!sides.starts_over(launch, Err(&RpcError::new(code))));
        command
    }

    #[test]
    fn a_side_chat_that_may_exist_is_asked_for_again_instead_of_created_twice() {
        let mut sides = SideLaunches::default();
        assert_eq!(lose(&mut sides, "1", ErrorCode::ServerBusy), "1");
        assert_eq!(lose(&mut sides, "2", ErrorCode::Disconnected), "2");
        let other = sides.begin(&"other".into(), ClientMsgId::from_raw("3"));
        assert_eq!(other.command.as_str(), "3");
        assert_eq!(lose(&mut sides, "4", ErrorCode::ServerBusy), "2");
        let (launch, command) = begin(&mut sides, "5");
        assert_eq!(command, "2");
        assert!(!sides.starts_over(launch, Ok(&side(0))));
        assert_eq!(begin(&mut sides, "6").1, "6");
    }

    #[test]
    fn an_earlier_side_chat_that_is_gone_or_in_use_gives_way_to_a_new_one() {
        let mut sides = SideLaunches::default();
        let gone = RpcError::new(ErrorCode::NotFound);
        let used = side(7);
        for found in [Err(&gone), Ok(&used)] {
            lose(&mut sides, "old", ErrorCode::Disconnected);
            let (launch, _) = begin(&mut sides, "unused");
            assert!(sides.starts_over(launch, found));
            let (launch, command) = begin(&mut sides, "new");
            assert_eq!(command, "new");
            assert!(!sides.starts_over(launch, found));
        }
    }
}
