use std::fmt;

use serde::{Deserialize, Serialize};

use crate::error::{ErrorCode, RpcError};

#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
pub struct ProtocolVersion {
    pub major: u16,
    pub minor: u16,
}

pub const PROTOCOL_VERSION: ProtocolVersion = ProtocolVersion { major: 1, minor: 0 };

impl ProtocolVersion {
    pub fn negotiate(self, peer: ProtocolVersion) -> Result<ProtocolVersion, RpcError> {
        if self.major != peer.major {
            return Err(RpcError::new(ErrorCode::ProtocolMismatch)
                .with("local_major", self.major)
                .with("peer_major", peer.major));
        }
        Ok(ProtocolVersion {
            major: self.major,
            minor: self.minor.min(peer.minor),
        })
    }
}

impl fmt::Display for ProtocolVersion {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{}.{}", self.major, self.minor)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn same_major_picks_lower_minor() {
        let ours = ProtocolVersion { major: 1, minor: 3 };
        let theirs = ProtocolVersion { major: 1, minor: 1 };
        assert_eq!(ours.negotiate(theirs).unwrap(), theirs);
        assert_eq!(theirs.negotiate(ours).unwrap(), theirs);
    }

    #[test]
    fn different_major_is_rejected_with_code() {
        let err = PROTOCOL_VERSION
            .negotiate(ProtocolVersion { major: 2, minor: 0 })
            .unwrap_err();
        assert_eq!(err.code, ErrorCode::ProtocolMismatch);
        assert_eq!(err.params["peer_major"], 2);
    }
}
