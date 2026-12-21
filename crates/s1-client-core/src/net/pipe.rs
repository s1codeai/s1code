use std::io;
use std::sync::atomic::{AtomicU64, Ordering};

use base64::{Engine as _, engine::general_purpose::STANDARD};
use s1_protocol::browser::{FORWARD_CHUNK, ForwardData, ForwardPort, ForwardStream};
use s1_protocol::ops::{ForwardClose, ForwardOpen, ForwardRead, ForwardWrite};

use super::SessionHandle;

static NEXT: AtomicU64 = AtomicU64::new(1);

pub struct Pipe {
    session: SessionHandle,
    key: ForwardStream,
}

impl Pipe {
    pub async fn open(session: &SessionHandle, port: u16) -> io::Result<Self> {
        let stream = NEXT.fetch_add(1, Ordering::Relaxed);
        let pipe = Self {
            session: session.clone(),
            key: ForwardStream { stream },
        };
        session
            .request::<ForwardOpen>(&ForwardPort { port, stream })
            .await
            .map_err(io::Error::other)?;
        Ok(pipe)
    }

    pub async fn write(&self, bytes: &[u8]) -> io::Result<()> {
        let data = STANDARD.encode(bytes);
        self.session
            .request::<ForwardWrite>(&ForwardData {
                stream: self.key.stream,
                data,
            })
            .await
            .map_err(io::Error::other)?;
        Ok(())
    }

    pub async fn read(&self) -> io::Result<Vec<u8>> {
        let bytes = self
            .session
            .request::<ForwardRead>(&self.key)
            .await
            .map_err(io::Error::other)?;
        if bytes.len() > FORWARD_CHUNK.div_ceil(3) * 4 {
            return Err(io::ErrorKind::InvalidData.into());
        }
        STANDARD.decode(bytes).map_err(io::Error::other)
    }
}

impl Drop for Pipe {
    fn drop(&mut self) {
        if let Err(error) = self.session.ask::<ForwardClose>(&self.key) {
            self.session
                .note(format_args!("preview close failed: {}", error.code));
        }
    }
}
