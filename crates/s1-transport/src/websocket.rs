use bytes::Bytes;
use futures::{SinkExt, StreamExt};
use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio_tungstenite::WebSocketStream;
pub use tokio_tungstenite::tungstenite::Error;
use tokio_tungstenite::tungstenite::{Message, protocol::WebSocketConfig};

use crate::Connection;
use crate::conn::Io;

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

pub fn connection<S: Io, H: Send + 'static>(socket: WebSocketStream<S>, hold: H) -> Connection {
    let (rpc, bridge) = tokio::io::duplex(crate::SOCKET_CHUNK);
    let (mut reader, mut writer) = tokio::io::split(bridge);
    let (mut outgoing, mut incoming) = socket.split();
    tokio::spawn(async move {
        let _hold = hold;
        let uploading = async {
            let mut chunk = vec![0; crate::SOCKET_CHUNK];
            loop {
                let size = reader.read(&mut chunk).await?;
                if size == 0 {
                    return outgoing.close().await;
                }
                outgoing
                    .send(Message::Binary(Bytes::copy_from_slice(&chunk[..size])))
                    .await?;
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
    Connection::new(rpc)
}
