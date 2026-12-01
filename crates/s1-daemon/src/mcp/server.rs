use std::convert::Infallible;
use std::sync::Arc;

use bytes::Bytes;
use http::{Request, Response, StatusCode, header};
use http_body_util::combinators::BoxBody;
use http_body_util::{BodyExt, Full};
use hyper::body::Incoming;
use hyper::server::conn::http1;
use hyper::service::service_fn;
use hyper_util::rt::TokioIo;
use rmcp::transport::streamable_http_server::session::never::NeverSessionManager;
use rmcp::transport::streamable_http_server::{StreamableHttpServerConfig, StreamableHttpService};
use tokio::net::TcpListener;

use super::handler::Handler;
use crate::engine::Engine;

type Service = StreamableHttpService<Handler, NeverSessionManager>;

pub async fn start(engine: Arc<Engine>) -> std::io::Result<String> {
    let listener = TcpListener::bind(("127.0.0.1", 0)).await?;
    let port = listener.local_addr()?.port();
    let endpoint = format!("http://127.0.0.1:{port}/mcp");
    let factory_engine = engine.clone();
    let service: Service = StreamableHttpService::new(
        move || {
            Ok(Handler {
                engine: factory_engine.clone(),
            })
        },
        Arc::new(NeverSessionManager::default()),
        StreamableHttpServerConfig::default()
            .with_legacy_session_mode(false)
            .with_json_response(true)
            .with_sse_keep_alive(None),
    );
    tokio::spawn(async move {
        loop {
            let (stream, _) = match listener.accept().await {
                Ok(accepted) => accepted,
                Err(err) => {
                    tracing::warn!("mcp accept failed: {err}");
                    tokio::time::sleep(std::time::Duration::from_millis(100)).await;
                    continue;
                }
            };
            let engine = engine.clone();
            let service = service.clone();
            tokio::spawn(async move {
                let handler = service_fn(move |request| {
                    let engine = engine.clone();
                    let service = service.clone();
                    async move { route(engine, service, request).await }
                });
                if let Err(err) = http1::Builder::new()
                    .serve_connection(TokioIo::new(stream), handler)
                    .await
                {
                    tracing::debug!("mcp connection ended: {err}");
                }
            });
        }
    });
    Ok(endpoint)
}

fn plain(status: StatusCode, body: &'static str) -> Response<BoxBody<Bytes, Infallible>> {
    let mut response = Response::new(Full::new(Bytes::from_static(body.as_bytes())).boxed());
    *response.status_mut() = status;
    if status == StatusCode::UNAUTHORIZED {
        response.headers_mut().insert(
            header::WWW_AUTHENTICATE,
            header::HeaderValue::from_static("Bearer"),
        );
    }
    response
}

fn bearer_token(headers: &http::HeaderMap) -> Option<&str> {
    headers
        .get(header::AUTHORIZATION)?
        .to_str()
        .ok()?
        .strip_prefix("Bearer ")
        .map(str::trim)
        .filter(|token| !token.is_empty())
}

async fn route(
    engine: Arc<Engine>,
    service: Service,
    mut request: Request<Incoming>,
) -> Result<Response<BoxBody<Bytes, Infallible>>, Infallible> {
    if let Some(token) = request
        .uri()
        .path()
        .strip_prefix(crate::attachments::UPLOAD_PREFIX)
        .map(str::to_owned)
    {
        return Ok(super::upload::receive(&engine, &token, request).await);
    }
    if request.uri().path() != "/mcp" {
        return Ok(plain(StatusCode::NOT_FOUND, "not found"));
    }
    let scope =
        bearer_token(request.headers()).and_then(|token| engine.mcp().registry.resolve(token));
    let Some(scope) = scope else {
        return Ok(plain(StatusCode::UNAUTHORIZED, "unauthorized"));
    };
    request.extensions_mut().insert(scope);
    Ok(service.handle(request).await)
}
