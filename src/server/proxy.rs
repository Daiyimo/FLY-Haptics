use crate::server::ServerState;
use crate::server::handlers::{error_response, requested_headers};
use axum::body::Body;
use axum::http::{HeaderMap, Method, StatusCode, header};
use axum::response::Response;
use std::sync::OnceLock;
use std::time::Duration;

pub async fn forward(
    state: &ServerState,
    method: Method,
    uri: &axum::http::Uri,
    headers: &HeaderMap,
    body: Vec<u8>,
) -> Response {
    let Some(address) = state.engine.endpoint() else {
        return error_response(&crate::Error::api(
            StatusCode::SERVICE_UNAVAILABLE,
            "Fusion 引擎尚未就绪",
        ));
    };
    let target = format!(
        "http://{address}{}",
        uri.path_and_query()
            .map(|value| value.as_str())
            .unwrap_or(uri.path())
    );
    let mut request = client().request(method, target);
    let excluded = requested_headers(headers);
    for (name, value) in headers.iter() {
        if excluded.contains(name.as_str())
            || name == header::HOST
            || name == header::CONTENT_LENGTH
            || name == header::ORIGIN
            || name == header::REFERER
        {
            continue;
        }
        request = request.header(name, value);
    }
    request = request.body(body);
    let response = match tokio::time::timeout(Duration::from_secs(65), request.send()).await {
        Ok(Ok(response)) => response,
        Ok(Err(_)) | Err(_) => {
            return error_response(&crate::Error::api(
                StatusCode::BAD_GATEWAY,
                "Fusion 引擎未返回响应",
            ));
        }
    };
    let status = response.status();
    let mut builder = Response::builder().status(status);
    let excluded = requested_headers(response.headers());
    for (name, value) in response.headers() {
        if excluded.contains(name.as_str()) || name == header::CONTENT_LENGTH {
            continue;
        }
        builder = builder.header(name, value);
    }
    let body = Body::from_stream(response.bytes_stream());
    match builder.body(body) {
        Ok(response) => response,
        Err(_) => error_response(&crate::Error::message("无法构建 Fusion 响应")),
    }
}

fn client() -> &'static reqwest::Client {
    static CLIENT: OnceLock<reqwest::Client> = OnceLock::new();
    CLIENT.get_or_init(|| {
        reqwest::Client::builder()
            .redirect(reqwest::redirect::Policy::none())
            .connect_timeout(Duration::from_secs(2))
            .pool_max_idle_per_host(0)
            .build()
            .expect("创建 Fusion 代理客户端失败")
    })
}
