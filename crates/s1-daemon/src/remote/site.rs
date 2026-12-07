use bytes::Bytes;
use http::{Method, Request, Response, StatusCode};
use http_body_util::{BodyExt, Full};
use hyper::body::Incoming;
use std::path::{Path, PathBuf};
use tower_http::services::ServeDir;

pub(super) struct Site {
    root: PathBuf,
}
impl Site {
    pub(super) fn locate(home: &Path) -> Self {
        let installed = std::env::current_exe()
            .ok()
            .and_then(|p| p.parent().map(Path::to_path_buf));
        let root = std::env::var_os("S1_WEB_ROOT")
            .map(PathBuf::from)
            .or_else(|| {
                installed.and_then(|dir| {
                    [dir.join("web"), dir.join("../Resources/web")]
                        .into_iter()
                        .find(|root| root.join("index.html").is_file())
                })
            })
            .unwrap_or_else(|| home.join("web"));
        Self { root }
    }
    pub(super) fn serves(request: &Request<Incoming>) -> bool {
        use s1_protocol::remote::{DESCRIPTOR, PAIR, RPC_TICKET, SOCKET, TOKEN};
        matches!(*request.method(), Method::GET | Method::HEAD)
            && !matches!(
                request.uri().path(),
                DESCRIPTOR | PAIR | SOCKET | TOKEN | RPC_TICKET | "/healthz"
            )
    }
    pub(super) fn available(&self) -> bool {
        self.root.join("index.html").is_file()
    }
    pub(super) async fn respond(
        &self,
        request: Request<Incoming>,
    ) -> Response<http_body_util::combinators::UnsyncBoxBody<Bytes, std::io::Error>> {
        match ServeDir::new(&self.root).try_call(request).await {
            Ok(response) => response.map(BodyExt::boxed_unsync),
            Err(e) => {
                tracing::error!(%e,"remote web asset read failed");
                super::empty(StatusCode::INTERNAL_SERVER_ERROR).map(box_body)
            }
        }
    }
}

pub(super) fn box_body(
    body: Full<Bytes>,
) -> http_body_util::combinators::UnsyncBoxBody<Bytes, std::io::Error> {
    body.map_err(|never| match never {}).boxed_unsync()
}
