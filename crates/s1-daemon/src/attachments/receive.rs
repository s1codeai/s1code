use std::time::Duration;

use bytes::Bytes;
use http_body_util::BodyExt;
use hyper::body::Incoming;

const IDLE: Duration = Duration::from_secs(30);
const DRAIN_LIMIT: u64 = 1024 * 1024;

pub(crate) enum Broken {
    Interrupted,
    Oversized(u64),
}

pub(crate) struct Arriving<'a> {
    body: &'a mut Incoming,
    limit: u64,
    pub received: u64,
}

impl<'a> Arriving<'a> {
    pub(crate) fn new(body: &'a mut Incoming, limit: u64) -> Self {
        Self {
            body,
            limit,
            received: 0,
        }
    }

    pub(crate) async fn next(&mut self) -> Result<Option<Bytes>, Broken> {
        loop {
            let frame = match tokio::time::timeout(IDLE, self.body.frame()).await {
                Ok(Some(Ok(frame))) => frame,
                Ok(None) => return Ok(None),
                Ok(Some(Err(_))) | Err(_) => return Err(Broken::Interrupted),
            };
            let Ok(chunk) = frame.into_data() else {
                continue;
            };
            self.received += chunk.len() as u64;
            if self.received > self.limit {
                return Err(Broken::Oversized(self.received));
            }
            return Ok(Some(chunk));
        }
    }
}

pub(crate) async fn drain(body: &mut Incoming) {
    let mut drained = 0u64;
    while drained <= DRAIN_LIMIT {
        match tokio::time::timeout(IDLE, body.frame()).await {
            Ok(Some(Ok(frame))) => {
                drained += frame.data_ref().map_or(0, |data| data.len() as u64);
            }
            Ok(Some(Err(_)) | None) | Err(_) => return,
        }
    }
}
