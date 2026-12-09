use std::sync::Arc;
use std::time::Duration;

use futures::{SinkExt, StreamExt};
use s1_daemon::engine::Engine;
use s1_protocol::rpc::{Request, ServerMessage};
use s1_transport::Connection;
use tokio::net::{TcpListener, TcpStream};
use tokio_tungstenite::tungstenite::Message;
use tokio_tungstenite::tungstenite::handshake::server;
use tokio_tungstenite::tungstenite::http::{StatusCode, header};
use tokio_tungstenite::tungstenite::protocol::WebSocketConfig;

#[derive(Clone)]
pub struct Access {
    origin: String,
    secret: String,
}

impl Access {
    pub fn from_env() -> anyhow::Result<Self> {
        let origin = std::env::var("S1_DEV_WS_ORIGIN")?;
        let secret = std::env::var("S1_DEV_WS_SECRET")?;
        anyhow::ensure!(
            origin
                .strip_prefix("http://127.0.0.1:")
                .and_then(|port| port.parse::<u16>().ok())
                .is_some_and(|port| port != 0),
            "expected a loopback developer web origin"
        );
        anyhow::ensure!(
            secret.len() == 64 && secret.bytes().all(|b| b.is_ascii_hexdigit()),
            "expected a random developer web secret"
        );
        Ok(Self { origin, secret })
    }

    fn accepts(&self, request: &server::Request) -> bool {
        request.uri() == "/socket"
            && request
                .headers()
                .get(header::ORIGIN)
                .is_some_and(|origin| origin == self.origin.as_str())
            && request
                .headers()
                .get("x-s1-dev-secret")
                .is_some_and(|provided| {
                    let bytes = provided.as_bytes();
                    bytes.len() == self.secret.len()
                        && bytes
                            .iter()
                            .zip(self.secret.bytes())
                            .fold(0, |diff, (given, expected)| diff | (given ^ expected))
                            == 0
                })
    }
}

impl server::Callback for Access {
    fn on_request(
        self,
        request: &server::Request,
        response: server::Response,
    ) -> Result<server::Response, server::ErrorResponse> {
        if self.accepts(request) {
            Ok(response)
        } else {
            let mut rejected = server::ErrorResponse::new(None);
            *rejected.status_mut() = StatusCode::FORBIDDEN;
            Err(rejected)
        }
    }
}

pub async fn start(engine: Arc<Engine>, access: Access) -> anyhow::Result<u16> {
    let listener = TcpListener::bind(("127.0.0.1", 0)).await?;
    let port = listener.local_addr()?.port();
    tokio::spawn(async move {
        while let Ok((socket, _)) = listener.accept().await {
            tokio::spawn(forward(socket, engine.clone(), access.clone()));
        }
    });
    Ok(port)
}

async fn forward(socket: TcpStream, engine: Arc<Engine>, access: Access) -> anyhow::Result<()> {
    let config = WebSocketConfig::default().max_message_size(Some(4 * 1024 * 1024));
    let websocket = tokio::time::timeout(
        Duration::from_secs(5),
        tokio_tungstenite::accept_hdr_async_with_config(socket, access, Some(config)),
    )
    .await??;
    let _closing = engine.closing();
    let (dev, rpc) = tokio::io::duplex(64 * 1024);
    tokio::spawn(s1_daemon::rpc::server::handle_as(
        engine,
        Connection::new(rpc),
        s1_daemon::rpc::server::Principal::DebugWeb,
        std::future::pending(),
    ));
    let (mut writer, mut reader) = Connection::new(dev).split();
    let (mut outgoing, mut incoming) = websocket.split();

    tokio::select! {
        result = async {
            while let Some(message) = incoming.next().await.transpose()? {
                match message {
                    Message::Text(text) => {
                        let request: Request = serde_json::from_str(&text)?;
                        writer.send_json(&request).await?;
                    }
                    Message::Close(_) => break,
                    Message::Binary(_) => anyhow::bail!("expected a JSON text frame"),
                    _ => {}
                }
            }
            Ok(())
        } => result,
        result = async {
            while let Some(message) = reader.recv_json::<ServerMessage>().await? {
                outgoing.send(Message::Text(serde_json::to_string(&message)?.into())).await?;
            }
            Ok(())
        } => result,
    }
}
