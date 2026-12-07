use std::convert::Infallible;
use std::net::{IpAddr, SocketAddr};
use std::sync::Arc;

use bytes::Bytes;
use http::{Method, Request, Response, StatusCode, Uri};
use http_body_util::Full;
use hyper::body::Incoming;
use hyper::server::conn::http1;
use hyper::service::service_fn;
use hyper_util::rt::TokioIo;
use tokio::net::TcpListener;
use tokio_tungstenite::{
    WebSocketStream,
    tungstenite::{handshake::server::create_response_with_body, protocol::Role},
};

use crate::engine::Engine;

fn private(ip: IpAddr) -> bool {
    match ip.to_canonical() {
        IpAddr::V4(ip) => {
            ip.is_loopback()
                || ip.is_private()
                || (ip.octets()[0] == 100 && (64..128).contains(&ip.octets()[1]))
        }
        IpAddr::V6(ip) => ip.is_loopback() || ip.segments()[..3] == [0xfd7a, 0x115c, 0xa1e0],
    }
}

pub async fn listen(
    engine: Arc<Engine>,
    bind: SocketAddr,
    authorize: impl Fn(&Uri) -> bool + Send + Sync + 'static,
) -> std::io::Result<SocketAddr> {
    if !private(bind.ip()) && !bind.ip().is_unspecified() {
        return Err(std::io::ErrorKind::InvalidInput.into());
    }
    let listener = TcpListener::bind(bind).await?;
    let address = listener.local_addr()?;
    let authorize = Arc::new(authorize);
    tokio::spawn(async move {
        while let Ok((stream, peer)) = listener.accept().await {
            if !private(peer.ip()) || !stream.local_addr().is_ok_and(|local| private(local.ip())) {
                continue;
            }
            let engine = engine.clone();
            let authorize = authorize.clone();
            tokio::spawn(async move {
                let handler = service_fn(move |request| {
                    let engine = engine.clone();
                    let authorize = authorize.clone();
                    async move { Ok::<_, Infallible>(route(engine, request, &*authorize)) }
                });
                if let Err(error) = http1::Builder::new()
                    .serve_connection(TokioIo::new(stream), handler)
                    .with_upgrades()
                    .await
                {
                    tracing::debug!(%error, "remote connection closed");
                }
            });
        }
    });
    Ok(address)
}

fn empty(status: StatusCode) -> Response<Full<Bytes>> {
    let mut response = Response::new(Full::new(Bytes::new()));
    *response.status_mut() = status;
    response
}

fn route(
    engine: Arc<Engine>,
    mut request: Request<Incoming>,
    authorize: &impl Fn(&Uri) -> bool,
) -> Response<Full<Bytes>> {
    if request.method() == Method::GET && request.uri().path() == "/healthz" {
        return empty(StatusCode::NO_CONTENT);
    }
    if request.method() != Method::GET || request.uri().path() != "/ws" {
        return empty(StatusCode::NOT_FOUND);
    }
    if !authorize(request.uri()) {
        return empty(StatusCode::UNAUTHORIZED);
    }
    let Ok(response) = create_response_with_body(&request, || Full::new(Bytes::new())) else {
        return empty(StatusCode::BAD_REQUEST);
    };
    let upgrade = hyper::upgrade::on(&mut request);
    tokio::spawn(async move {
        if let Ok(stream) = upgrade.await {
            let socket = WebSocketStream::from_raw_socket(
                TokioIo::new(stream),
                Role::Server,
                Some(s1_transport::websocket::config()),
            )
            .await;
            crate::rpc::server::handle_connection(
                engine,
                s1_transport::websocket::connection(socket),
            )
            .await;
        }
    });
    response
}
