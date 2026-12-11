use crate::assets::Assets;
use crate::error::Error;
use crate::models::ApiErrorBody;
use crate::server::ServerState;
use crate::server::proxy;
use crate::server::routes;
use axum::body::Body;
use axum::extract::State;
use axum::http::request::Request;
use axum::http::{HeaderMap, Method, StatusCode, header};
use axum::response::Response;
use percent_encoding::percent_decode_str;
use serde_json::Value;
use std::collections::HashSet;

pub async fn dispatch(State(state): State<ServerState>, request: Request<Body>) -> Response {
    let (mut parts, body) = request.into_parts();
    let expected_host = state.expected_host.clone();
    let host_ok = parts
        .headers
        .get(header::HOST)
        .and_then(|value| value.to_str().ok())
        .is_some_and(|value| value == expected_host);
    if !host_ok {
        return finalize(
            simple_error(StatusCode::FORBIDDEN, "请使用本机地址打开 FLY-Haptics"),
            false,
        );
    }
    let path = parts.uri.path().to_string();
    let api = path.starts_with("/api/");
    if !api {
        if !matches!(parts.method, Method::GET | Method::HEAD) {
            return finalize(
                simple_error(StatusCode::METHOD_NOT_ALLOWED, "请求方法不可用"),
                false,
            );
        }
        return finalize(static_response(&path, parts.method == Method::HEAD), false);
    }
    parts.headers.insert(
        header::CACHE_CONTROL,
        "no-store".parse().expect("缓存头无效"),
    );
    let origin = parts
        .headers
        .get(header::ORIGIN)
        .and_then(|value| value.to_str().ok())
        .unwrap_or("");
    let expected_origin = format!("http://{expected_host}");
    if (!origin.is_empty() && origin != expected_origin)
        || (parts.method == Method::POST
            && parts
                .headers
                .get("x-fly-haptics")
                .and_then(|value| value.to_str().ok())
                != Some("1"))
    {
        return finalize(
            simple_error(StatusCode::FORBIDDEN, "请从 FLY-Haptics 页面提交请求"),
            true,
        );
    }
    let response = match route(state, axum::http::Request::from_parts(parts, body)).await {
        Ok(response) => response,
        Err(error) => error_response(&error),
    };
    finalize(response, true)
}

async fn route(state: ServerState, request: Request<Body>) -> Result<Response, Error> {
    let path = request.uri().path().to_string();
    let method = request.method().clone();
    let headers = request.headers().clone();
    match (path.as_str(), method.as_str()) {
        ("/api/bridge/capabilities", "GET") => Ok(json_response(
            StatusCode::OK,
            &serde_json::to_value(state.bridge.capabilities())?,
        )),
        ("/api/bridge", "POST") => {
            require_content_type(&headers, "application/json")?;
            let body = read_body(request.into_body(), 64 * 1024).await?;
            let envelope: crate::bridge::Envelope = serde_json::from_slice(&body)
                .map_err(|_| Error::api(StatusCode::BAD_REQUEST, "桥接请求格式无效"))?;
            let ack = state.bridge.handle(envelope).await?;
            Ok(json_response(StatusCode::OK, &ack))
        }
        ("/api/app", "GET") => Ok(json_response(StatusCode::OK, &state.engine.status())),
        ("/api/app/hidhide", "GET") => Ok(json_response(
            StatusCode::OK,
            &serde_json::json!({
                "installed": crate::platform::hidhide_installed(),
                "required": false,
            }),
        )),
        ("/api/app/startup", "GET") => Ok(json_response(
            StatusCode::OK,
            &serde_json::json!({"enabled": crate::platform::starts_at_login()?}),
        )),
        ("/api/app/startup", "POST") => {
            require_content_type(&headers, "application/json")?;
            let body = read_body(request.into_body(), 1024).await?;
            let enabled = serde_json::from_slice::<Value>(&body)
                .ok()
                .and_then(|input| input.get("enabled").and_then(Value::as_bool))
                .ok_or_else(|| Error::api(StatusCode::BAD_REQUEST, "请选择是否随 Windows 启动"))?;
            crate::platform::set_starts_at_login(enabled)?;
            Ok(json_response(
                StatusCode::OK,
                &serde_json::json!({"enabled": enabled}),
            ))
        }
        ("/api/app/quit", "POST") => {
            let _ = state.quit.send(());
            Ok(json_response(
                StatusCode::OK,
                &serde_json::json!({"ok": true}),
            ))
        }
        ("/api/app/ds-test", "GET") => Ok(json_response(
            StatusCode::OK,
            &serde_json::to_value(state.ds_test.state().await?)?,
        )),
        ("/api/app/ds-test", "POST") => {
            require_content_type(&headers, "application/json")?;
            let body = read_body(request.into_body(), 1024).await?;
            let input: Value = serde_json::from_slice(&body)
                .map_err(|_| Error::api(StatusCode::BAD_REQUEST, "测试请求格式无效"))?;
            match input.get("action").and_then(Value::as_str) {
                Some("start") => state
                    .ds_test
                    .start()
                    .await
                    .map_err(|error| Error::api(StatusCode::CONFLICT, error.to_string()))?,
                Some("stop") => state.ds_test.stop().await,
                _ => return Err(Error::api(StatusCode::BAD_REQUEST, "测试操作无效")),
            }
            Ok(json_response(
                StatusCode::OK,
                &serde_json::to_value(state.ds_test.state().await?)?,
            ))
        }
        ("/api/app/presets", "GET") => {
            require_engine(&state)?;
            Ok(json_response(
                StatusCode::OK,
                &serde_json::to_value(state.presets.list()?)?,
            ))
        }
        ("/api/app/presets", "POST") => {
            require_engine(&state)?;
            require_content_type(&headers, "application/json")?;
            let body = read_body(request.into_body(), 128 * 1024).await?;
            let change: crate::presets::PresetChange = serde_json::from_slice(&body)
                .map_err(|_| Error::api(StatusCode::BAD_REQUEST, "预设内容无效"))?;
            Ok(json_response(
                StatusCode::OK,
                &serde_json::to_value(state.presets.apply(change)?)?,
            ))
        }
        _ => {
            if !routes::exists(&path) {
                return Err(Error::api(StatusCode::NOT_FOUND, "接口不存在"));
            }
            if !routes::allows(&path, &method) {
                return Err(Error::api(StatusCode::METHOD_NOT_ALLOWED, "请求方法不可用"));
            }
            if method == Method::POST {
                let (max, content_type) = if path == "/api/audio-link/adapter" {
                    (64 * 1024 * 1024, "application/octet-stream")
                } else {
                    (512 * 1024, "application/json")
                };
                require_content_type(&headers, content_type)?;
                let declared = headers
                    .get(header::CONTENT_LENGTH)
                    .and_then(|value| value.to_str().ok())
                    .and_then(|value| value.parse::<u64>().ok());
                if declared.is_some_and(|length| length > max as u64) {
                    return Err(Error::api(
                        StatusCode::from_u16(413).expect("413 状态码无效"),
                        "请求大小无效",
                    ));
                }
                let uri = request.uri().clone();
                let body = read_body(request.into_body(), max).await?;
                Ok(proxy::forward(&state, method, &uri, &headers, body).await)
            } else {
                Ok(proxy::forward(&state, method, request.uri(), &headers, Vec::new()).await)
            }
        }
    }
}

fn require_engine(state: &ServerState) -> Result<(), Error> {
    if state.engine.endpoint().is_none() {
        Err(Error::api(
            StatusCode::SERVICE_UNAVAILABLE,
            "运行目录尚未就绪",
        ))
    } else {
        Ok(())
    }
}

fn require_content_type(headers: &HeaderMap, expected: &str) -> Result<(), Error> {
    if content_type(headers) != Some(expected) {
        Err(Error::api(
            StatusCode::UNSUPPORTED_MEDIA_TYPE,
            "请求格式无效",
        ))
    } else {
        Ok(())
    }
}

async fn read_body(body: Body, max: usize) -> Result<Vec<u8>, Error> {
    let bytes = axum::body::to_bytes(body, max).await.map_err(|_| {
        Error::api(
            StatusCode::from_u16(413).expect("413 状态码无效"),
            "请求大小无效",
        )
    })?;
    Ok(bytes.to_vec())
}

fn static_response(path: &str, head: bool) -> Response {
    let decoded = match percent_decode_str(path).decode_utf8() {
        Ok(decoded) => decoded,
        Err(_) => return simple_error(StatusCode::NOT_FOUND, "文件不存在"),
    };
    if decoded.contains('\\') || decoded.contains('\0') {
        return simple_error(StatusCode::NOT_FOUND, "文件不存在");
    }
    let normalized = decoded
        .strip_prefix("/release/")
        .unwrap_or(&decoded)
        .trim_start_matches('/');
    let key = if normalized.is_empty() || normalized.ends_with('/') {
        format!("{normalized}index.html")
    } else {
        normalized.to_string()
    };
    if key
        .split('/')
        .any(|segment| segment == "." || segment == "..")
    {
        return simple_error(StatusCode::NOT_FOUND, "文件不存在");
    }
    let Some(data) = Assets::page(&key) else {
        return simple_error(StatusCode::NOT_FOUND, "文件不存在");
    };
    let mime = mime_guess::from_path(&key).first_or_octet_stream();
    let mut builder = Response::builder().status(StatusCode::OK);
    builder = builder
        .header(header::CONTENT_TYPE, mime.essence_str().to_string())
        .header(header::CONTENT_LENGTH, data.len().to_string());
    let body = if head {
        Body::empty()
    } else {
        Body::from(data.to_vec())
    };
    match builder.body(body) {
        Ok(response) => response,
        Err(_) => simple_error(StatusCode::INTERNAL_SERVER_ERROR, "无法构建静态响应"),
    }
}

fn finalize(mut response: Response, api: bool) -> Response {
    let headers = response.headers_mut();
    headers.insert(
        header::X_CONTENT_TYPE_OPTIONS,
        "nosniff".parse().expect("响应头无效"),
    );
    headers.insert(
        header::REFERRER_POLICY,
        "no-referrer".parse().expect("响应头无效"),
    );
    if api {
        headers.insert(
            header::CACHE_CONTROL,
            "no-store".parse().expect("缓存头无效"),
        );
    }
    headers.insert(
        header::CONTENT_SECURITY_POLICY,
        "default-src 'self'; style-src 'self'; img-src 'self'; object-src 'none'; frame-ancestors 'none'; form-action 'none'"
            .parse()
            .expect("安全头无效"),
    );
    response
}

pub fn json_response(status: StatusCode, value: &Value) -> Response {
    let body = serde_json::to_vec(value).unwrap_or_else(|_| b"null".to_vec());
    Response::builder()
        .status(status)
        .header(header::CONTENT_TYPE, "application/json; charset=utf-8")
        .body(Body::from(body))
        .expect("构建 JSON 响应失败")
}

pub fn error_response(error: &Error) -> Response {
    let status = error.status().unwrap_or(StatusCode::INTERNAL_SERVER_ERROR);
    json_response(
        status,
        &serde_json::to_value(ApiErrorBody {
            error: error.to_string(),
        })
        .expect("序列化错误响应失败"),
    )
}

pub fn simple_error(status: StatusCode, message: &str) -> Response {
    json_response(status, &serde_json::json!({"error": message}))
}

pub const HOP_BY_HOP: &[&str] = &[
    "connection",
    "keep-alive",
    "proxy-authenticate",
    "proxy-authorization",
    "te",
    "trailer",
    "transfer-encoding",
    "upgrade",
];

pub fn is_hop_by_hop(name: &str) -> bool {
    HOP_BY_HOP.contains(&name) || name.starts_with("proxy-connection")
}

pub fn requested_headers(headers: &HeaderMap) -> HashSet<String> {
    let mut names = HOP_BY_HOP
        .iter()
        .map(|name| (*name).to_string())
        .collect::<HashSet<_>>();
    if let Some(connection) = headers
        .get(header::CONNECTION)
        .and_then(|value| value.to_str().ok())
    {
        for name in connection.split(',') {
            names.insert(name.trim().to_ascii_lowercase());
        }
    }
    names
}

pub fn content_type(headers: &HeaderMap) -> Option<&str> {
    headers
        .get(header::CONTENT_TYPE)
        .and_then(|value| value.to_str().ok())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::fusion::EngineRuntime;
    use crate::server::Dashboard;
    use axum::Router;
    use axum::http::HeaderName;
    use serde_json::json;
    use tokio::sync::watch;
    use tower::ServiceExt;

    async fn test_dashboard() -> (Dashboard, tokio::task::JoinHandle<()>) {
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let address = listener.local_addr().unwrap();
        let task = tokio::spawn(async move {
            let backend = Router::new().fallback(|request: Request<Body>| {
                let path = request.uri().path().to_string();
                async move {
                    let value = if path == "/api/audio-link/state" {
                        json!({"revision": 7, "gameSessionId": "session-1", "gameId": "system", "physicalDevice": {"devices": [{"key": "speaker-a", "name": "Speaker A"}]}})
                    } else {
                        json!({"ok": true})
                    };
                    json_response(StatusCode::OK, &value)
                }
            });
            let _ = axum::serve(listener, backend.into_make_service()).await;
        });
        let engine = EngineRuntime::with_endpoint(address);
        let (quit, _) = watch::channel(());
        (
            Dashboard::new("127.0.0.1:18831".parse().unwrap(), engine, quit),
            task,
        )
    }

    fn request(method: Method, path: &str, body: Option<&str>) -> Request<Body> {
        let mut builder = Request::builder()
            .method(method.clone())
            .uri(path)
            .header(header::HOST, "127.0.0.1:18831");
        if method == Method::POST {
            builder = builder.header(HeaderName::from_bytes(b"x-fly-haptics").unwrap(), "1");
        }
        if body.is_some() {
            builder = builder.header(header::CONTENT_TYPE, "application/json");
        }
        builder
            .body(Body::from(body.unwrap_or("").to_string()))
            .unwrap()
    }

    async fn send(
        dashboard: &Dashboard,
        request: Request<Body>,
    ) -> (StatusCode, HeaderMap, Vec<u8>) {
        let response = dashboard.router().oneshot(request).await.unwrap();
        let status = response.status();
        let headers = response.headers().clone();
        let body = axum::body::to_bytes(response.into_body(), 1024 * 1024)
            .await
            .unwrap();
        (status, headers, body.to_vec())
    }

    #[tokio::test]
    async fn bridge_and_capabilities_work() {
        let (dashboard, _task) = test_dashboard().await;
        let (status, _, body) = send(
            &dashboard,
            request(Method::GET, "/api/bridge/capabilities", None),
        )
        .await;
        assert_eq!(status, StatusCode::OK, "{}", String::from_utf8_lossy(&body));
        assert!(String::from_utf8_lossy(&body).contains("\"protocolVersion\":1"));
        let (status, _, body) = send(
            &dashboard,
            request(
                Method::POST,
                "/api/bridge",
                Some(r#"{"type":"hello","seq":1,"payload":{}}"#),
            ),
        )
        .await;
        assert_eq!(status, StatusCode::OK, "{}", String::from_utf8_lossy(&body));
        assert!(String::from_utf8_lossy(&body).contains("\"ok\":true"));
    }

    #[tokio::test]
    async fn bridge_rejects_invalid_envelope_and_unsupported_command() {
        let (dashboard, _task) = test_dashboard().await;
        let (status, _, _) = send(
            &dashboard,
            request(
                Method::POST,
                "/api/bridge",
                Some(r#"{"type":"hello","seq":0}"#),
            ),
        )
        .await;
        assert_eq!(status, StatusCode::BAD_REQUEST);
        let (status, _, body) = send(
            &dashboard,
            request(
                Method::POST,
                "/api/bridge",
                Some(r#"{"type":"setLed","seq":2,"payload":{}}"#),
            ),
        )
        .await;
        assert_eq!(status, StatusCode::OK);
        assert!(String::from_utf8_lossy(&body).contains("\"ok\":false"));
    }

    #[tokio::test]
    async fn security_guards_are_enforced() {
        let (dashboard, _task) = test_dashboard().await;
        let mut bad_host = request(Method::GET, "/api/app", None);
        bad_host
            .headers_mut()
            .insert(header::HOST, "evil.example".parse().unwrap());
        let (status, _, _) = send(&dashboard, bad_host).await;
        assert_eq!(status, StatusCode::FORBIDDEN);
        let mut bad_post = request(
            Method::POST,
            "/api/bridge",
            Some(r#"{"type":"hello","seq":1}"#),
        );
        bad_post
            .headers_mut()
            .remove(HeaderName::from_bytes(b"x-fly-haptics").unwrap());
        let (status, _, _) = send(&dashboard, bad_post).await;
        assert_eq!(status, StatusCode::FORBIDDEN);
    }

    #[tokio::test]
    async fn static_and_proxy_routes_work() {
        let (dashboard, _task) = test_dashboard().await;
        let (status, headers, body) = send(&dashboard, request(Method::GET, "/", None)).await;
        assert_eq!(status, StatusCode::OK);
        assert_eq!(headers[header::CONTENT_TYPE], "text/html");
        assert!(!body.is_empty());
        let (status, _, release) = send(&dashboard, request(Method::GET, "/release/", None)).await;
        assert_eq!(status, StatusCode::OK);
        assert_eq!(release, body);
        let (status, _, _) =
            send(&dashboard, request(Method::GET, "/release/../app.js", None)).await;
        assert_eq!(status, StatusCode::NOT_FOUND);
        let (status, _, _) = send(
            &dashboard,
            request(Method::GET, "/api/telemetry/observe", None),
        )
        .await;
        assert_eq!(status, StatusCode::OK);
        let (status, _, _) = send(&dashboard, request(Method::POST, "/api/info", None)).await;
        assert_eq!(status, StatusCode::METHOD_NOT_ALLOWED);
    }
}
