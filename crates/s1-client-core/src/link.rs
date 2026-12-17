use s1_protocol::ErrorCode;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum OfflineReason {
    DaemonUnreachable,
    DaemonBusy,
    DaemonMissing,
    DaemonStartFailed,
    DaemonStartTimeout,
    Disconnected,
    DaemonUpdateRequired,
    ClientUpdateRequired,
    Rejected(ErrorCode),
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Link {
    Connecting,
    Online,
    Offline(OfflineReason),
}
