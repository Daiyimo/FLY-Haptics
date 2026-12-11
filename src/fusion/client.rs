use crate::error::{AppResult, Error};
use axum::http::StatusCode;
use serde_json::Value;
use std::net::SocketAddr;
use std::time::Duration;

const HEADER_TIMEOUT: Duration = Duration::from_secs(3);
const CONNECT_TIMEOUT: Duration = Duration::from_secs(2);

#[derive(Clone)]
pub struct FusionClient {
    http: reqwest::Client,
}

impl Default for FusionClient {
    fn default() -> Self {
        Self::new()
    }
}

impl FusionClient {
    pub fn new() -> Self {
        let http = reqwest::Client::builder()
            .redirect(reqwest::redirect::Policy::none())
            .connect_timeout(CONNECT_TIMEOUT)
            .pool_max_idle_per_host(0)
            .build()
            .expect("创建 Fusion HTTP 客户端失败");
        Self { http }
    }

    pub async fn get(&self, address: SocketAddr, path: &str) -> AppResult<Value> {
        self.request(address, reqwest::Method::GET, path, None)
            .await
    }

    pub async fn post(&self, address: SocketAddr, path: &str, body: &Value) -> AppResult<Value> {
        self.request(address, reqwest::Method::POST, path, Some(body))
            .await
    }

    pub async fn command(&self, address: SocketAddr, body: Value) -> AppResult<Value> {
        self.post(address, "/api/audio-link/command", &body).await
    }

    async fn request(
        &self,
        address: SocketAddr,
        method: reqwest::Method,
        path: &str,
        body: Option<&Value>,
    ) -> AppResult<Value> {
        let mut request = self.http.request(method, format!("http://{address}{path}"));
        if let Some(body) = body {
            request = request.json(body);
        }
        let response = tokio::time::timeout(HEADER_TIMEOUT, request.send())
            .await
            .map_err(|_| Error::message("Fusion 引擎响应超时"))?
            .map_err(|_| Error::message("Fusion 引擎未返回响应"))?;
        let status = response.status();
        let value: Value = response.json().await?;
        if !status.is_success() {
            return Err(fusion_status_error(status, &value));
        }
        if let Some(object) = value.as_object() {
            if object.get("ok").and_then(Value::as_bool) == Some(false) {
                let message = object
                    .get("error")
                    .and_then(Value::as_str)
                    .unwrap_or("Fusion 命令失败");
                return Err(Error::message(format!("Fusion 命令失败：{message}")));
            }
        }
        Ok(value)
    }
}

pub fn fusion_status_error(status: StatusCode, value: &Value) -> Error {
    let message = value
        .get("error")
        .and_then(Value::as_str)
        .map(str::to_owned)
        .unwrap_or_else(|| format!("Fusion 命令失败（{}）", status.as_u16()));
    Error::Api {
        status,
        message: format!("Fusion 命令失败：{message}"),
    }
}
