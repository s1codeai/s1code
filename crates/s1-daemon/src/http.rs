use reqwest::{Client, ClientBuilder, RequestBuilder, Response};

pub(crate) fn https() -> ClientBuilder {
    Client::builder().https_only(true)
}

pub(crate) fn direct() -> ClientBuilder {
    https().redirect(reqwest::redirect::Policy::none())
}

#[cfg(test)]
pub(crate) fn loopback() -> ClientBuilder {
    direct().https_only(false).no_proxy()
}

pub(crate) async fn send(request: RequestBuilder) -> Result<Response, reqwest::Error> {
    request.send().await
}
