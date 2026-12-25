use std::{collections::VecDeque, io, path::Path};

const HTTP2_TTL: i64 = 24 * 60 * 60 * 1000;
const STALL_WINDOW: i64 = 5 * 60 * 1000;

pub(super) struct Policy {
    http2_since: Option<i64>,
    stalls: VecDeque<i64>,
    startups: u8,
    rejected: u8,
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub(super) enum Decision {
    Continue,
    RetryHttp2,
    Recover,
}

impl Policy {
    pub fn load(path: &Path) -> io::Result<Self> {
        let http2_since = match std::fs::read(path) {
            Ok(bytes) => Some(serde_json::from_slice(&bytes)?),
            Err(e) if e.kind() == io::ErrorKind::NotFound => None,
            Err(e) => return Err(e),
        };
        Ok(Self {
            http2_since,
            stalls: Default::default(),
            startups: 0,
            rejected: 0,
        })
    }

    pub fn http2(&self, now: i64) -> bool {
        self.http2_since
            .is_some_and(|since| (0..HTTP2_TTL).contains(&now.saturating_sub(since)))
    }

    pub fn observe(&mut self, line: &str, now: i64, explicit: bool) -> Decision {
        if line.contains("Register tunnel error from server side")
            && [
                "Unauthorized:",
                "Failed to get tunnel",
                "Tunnel not found",
                "Record for tunnel not found",
                "Invalid tunnel secret",
            ]
            .iter()
            .any(|reason| line.contains(reason))
        {
            self.rejected += 1;
            if self.rejected == 4 {
                self.rejected = 0;
                return Decision::Recover;
            }
        }
        if line.contains("Registered tunnel connection") {
            self.startups = 0;
            self.rejected = 0;
        }
        if explicit || self.http2(now) {
            return Decision::Continue;
        }
        if line.contains("timeout: no recent network activity") {
            self.stalls
                .retain(|at| now.saturating_sub(*at) < STALL_WINDOW);
            self.stalls.push_back(now);
        }
        if line.contains("initial tunnel connection failed")
            && (line.contains("context deadline exceeded")
                || line.contains("rpc: connection closed"))
        {
            self.startups = self.startups.saturating_add(1);
        }
        let blocks_quic = line.contains("precheck complete")
            && line.contains("hard_fail=false")
            && line.contains("suggested_protocol=http2");
        if blocks_quic
            || self.stalls.len() >= 30
            || self.startups >= 3
            || (line.contains("Registered tunnel connection") && line.contains("protocol=http2"))
        {
            self.http2_since = Some(now);
            self.startups = 0;
            self.stalls.clear();
            return Decision::RetryHttp2;
        }
        Decision::Continue
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn a_network_without_quic_switches_as_soon_as_the_connector_says_so() {
        let root = tempfile::tempdir().unwrap();
        let mut policy = Policy::load(&root.path().join("missing")).unwrap();
        let blocked = "2026-12-24T14:17:28Z INF precheck complete hard_fail=false run_id=703fece6-d6fb-4560-98d7-d7faf748712e suggested_protocol=http2";
        for other in [
            blocked.replace("=http2", "=quic"),
            blocked.replace("hard_fail=false", "hard_fail=true"),
        ] {
            assert_eq!(policy.observe(&other, 1, false), Decision::Continue);
        }
        assert_eq!(policy.observe(blocked, 2, true), Decision::Continue);
        assert_eq!(policy.observe(blocked, 3, false), Decision::RetryHttp2);
        assert!(policy.http2(4));
        assert_eq!(policy.observe(blocked, 5, false), Decision::Continue);
    }

    #[test]
    fn repeated_registration_failures_switch_for_one_day_and_honor_user_transport() {
        let root = tempfile::tempdir().unwrap();
        let mut policy = Policy::load(&root.path().join("missing")).unwrap();
        let failure = "initial tunnel connection failed: context deadline exceeded";
        for i in 0..3 {
            assert_eq!(policy.observe(failure, i, true), Decision::Continue);
        }
        for i in 0..2 {
            assert_eq!(policy.observe(failure, i, false), Decision::Continue);
        }
        assert_eq!(policy.observe(failure, 2, false), Decision::RetryHttp2);
        assert!(policy.http2(2 + HTTP2_TTL - 1));
        assert!(!policy.http2(2 + HTTP2_TTL));
        for _ in 0..3 {
            assert_eq!(
                policy.observe(
                    "Register tunnel error from server side: Unauthorized: invalid",
                    9,
                    false
                ),
                Decision::Continue
            );
        }
        assert_eq!(
            policy.observe(
                "Register tunnel error from server side: Unauthorized: invalid",
                10,
                false
            ),
            Decision::Recover
        );
    }
}
