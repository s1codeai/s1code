use reqwest::{Client, ClientBuilder, RequestBuilder, Response};

pub(crate) fn https() -> ClientBuilder {
    Client::builder().https_only(true)
}

pub(crate) fn direct() -> ClientBuilder {
    https().redirect(reqwest::redirect::Policy::none())
}

pub(crate) fn direct_any_scheme() -> ClientBuilder {
    Client::builder().redirect(reqwest::redirect::Policy::none())
}

#[cfg(any(all(test, unix), debug_assertions, feature = "fake-agent"))]
pub(crate) fn loopback() -> ClientBuilder {
    direct().https_only(false).no_proxy()
}

pub(crate) async fn send(request: RequestBuilder) -> Result<Response, reqwest::Error> {
    request.send().await
}
