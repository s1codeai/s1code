use std::io;
use std::net::{IpAddr, Ipv4Addr, SocketAddr};
use std::path::{Path, PathBuf};

use s1_protocol::remote::NetworkAccess;

pub(crate) struct Preference {
    path: PathBuf,
    explicit: Option<SocketAddr>,
}

impl Preference {
    pub(crate) fn at(home: &Path, explicit: Option<SocketAddr>) -> Self {
        Self {
            path: home.join("network-access.json"),
            explicit,
        }
    }

    fn enabled(&self) -> io::Result<bool> {
        match std::fs::read(&self.path) {
            Ok(data) => Ok(serde_json::from_slice(&data)?),
            Err(e) if e.kind() == io::ErrorKind::NotFound => Ok(false),
            Err(e) => Err(e),
        }
    }

    pub(super) fn open(&self) -> bool {
        self.explicit.is_some()
            || self.enabled().unwrap_or_else(|error| {
                tracing::error!(%error, "could not read the network access setting");
                true
            })
    }

    pub(crate) fn bind(&self) -> io::Result<SocketAddr> {
        let enabled = self.enabled()?;
        Ok(self.explicit.unwrap_or_else(|| {
            (
                if enabled {
                    Ipv4Addr::UNSPECIFIED
                } else {
                    Ipv4Addr::LOCALHOST
                },
                0,
            )
                .into()
        }))
    }

    pub(super) fn snapshot(
        &self,
        address: SocketAddr,
        dual_stack: bool,
        configurable: bool,
    ) -> io::Result<NetworkAccess> {
        Ok(NetworkAccess {
            enabled: self.enabled()?,
            active: match address.ip().to_canonical() {
                IpAddr::V4(ip) => ip.is_unspecified() || ip.is_private(),
                IpAddr::V6(ip) => ip.is_unspecified() && dual_stack,
            },
            locked: self.explicit.is_some() || !configurable,
        })
    }

    pub(super) fn configure(&self, enabled: bool) -> Result<(), s1_protocol::RpcError> {
        if self.explicit.is_some() {
            return Err(s1_protocol::ErrorCode::InvalidParams.into());
        }
        crate::atomic_file::write_atomic(&self.path, |file| {
            serde_json::to_writer(&mut *file, &enabled)?;
            file.sync_all()
        })
        .map_err(s1_protocol::RpcError::internal)
    }
}
