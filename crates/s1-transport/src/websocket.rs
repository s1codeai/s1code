use bytes::Bytes;
use futures::{SinkExt, StreamExt};
use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio_tungstenite::WebSocketStream;
pub use tokio_tungstenite::tungstenite::Error;
use tokio_tungstenite::tungstenite::Message;
use tokio_tungstenite::tungstenite::handshake::{client::generate_key, derive_accept_key};
use tokio_tungstenite::tungstenite::protocol::{Role, WebSocketConfig};

use crate::conn::Io;
use crate::{Connection, Traffic};

const OUTGOING_MESSAGE: usize = 4 * 1024;

pub fn config() -> WebSocketConfig {
    let limit = crate::SOCKET_MESSAGE_LIMIT;
    WebSocketConfig::default()
        .max_message_size(Some(limit))
        .max_frame_size(Some(limit))
}

pub async fn connect(url: &str) -> Result<Connection, Error> {
    let (socket, _) =
        tokio_tungstenite::connect_async_with_config(url, Some(config()), true).await?;
    Ok(connection(socket, ()))
}

pub struct Upgrade {
    key: String,
}

impl Upgrade {
    pub const ACCEPT: &'static str = "sec-websocket-accept";

    pub fn offer() -> Self {
        Self {
            key: generate_key(),
        }
    }

    pub fn headers(&self) -> [(&'static str, &str); 4] {
        [
            ("connection", "Upgrade"),
            ("upgrade", "websocket"),
            ("sec-websocket-version", "13"),
            ("sec-websocket-key", &self.key),
        ]
    }

    pub fn accepted(&self, answer: &[u8]) -> bool {
        derive_accept_key(self.key.as_bytes()).as_bytes() == answer
    }

    pub async fn connection<S: Io>(stream: S) -> Connection {
        let socket = WebSocketStream::from_raw_socket(stream, Role::Client, Some(config())).await;
        connection(socket, ())
    }
}

pub fn connection<S: Io, H: Send + 'static>(socket: WebSocketStream<S>, hold: H) -> Connection {
    let (rpc, bridge) = tokio::io::duplex(crate::SOCKET_CHUNK);
    let (mut reader, mut writer) = tokio::io::split(bridge);
    let (mut outgoing, mut incoming) = socket.split();
    let traffic = Traffic::default();
    let leaving = traffic.clone();
    tokio::spawn(async move {
        let _hold = hold;
        let uploading = async {
            let mut chunk = vec![0; OUTGOING_MESSAGE];
            loop {
                let size = reader.read(&mut chunk).await?;
                if size == 0 {
                    return outgoing.close().await;
                }
                outgoing
                    .send(Message::Binary(Bytes::copy_from_slice(&chunk[..size])))
                    .await?;
                leaving.record_sent(size);
            }
        };
        let downloading = async {
            while let Some(message) = incoming.next().await.transpose()? {
                match message {
                    Message::Binary(bytes) => writer.write_all(&bytes).await?,
                    Message::Close(_) => break,
                    Message::Ping(_) | Message::Pong(_) => continue,
                    Message::Text(_) | Message::Frame(_) => {
                        return Err(Error::Io(std::io::ErrorKind::InvalidData.into()));
                    }
                }
            }
            Ok(())
        };
        tokio::select! { _ = uploading => (), _ = downloading => () }
    });
    Connection::relayed(rpc, traffic)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn an_upgrade_is_accepted_only_for_its_own_key() {
        let sample = Upgrade {
            key: "dGhlIHNhbXBsZSBub25jZQ==".into(),
        };
        assert!(sample.accepted(b"s3pPLMBiTxaQ9kYGzzhZRbK+xOo="));
        assert!(!Upgrade::offer().accepted(b"s3pPLMBiTxaQ9kYGzzhZRbK+xOo="));
    }
}
