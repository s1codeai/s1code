use s1_protocol::ErrorCode;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum OfflineReason {
    DaemonUnreachable,
    DaemonMissing,
    DaemonStartFailed,
    DaemonStartTimeout,
    Disconnected,
    Rejected(ErrorCode),
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Link {
    Connecting,
    Online,
    Offline(OfflineReason),
}
