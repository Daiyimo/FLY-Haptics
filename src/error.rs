use axum::http::StatusCode;
use thiserror::Error;

pub type AppResult<T> = Result<T, Error>;

#[derive(Debug, Error)]
pub enum Error {
    #[error("{0}")]
    Message(String),
    #[error("HTTP {status}: {message}")]
    Api { status: StatusCode, message: String },
    #[error("Fusion 引擎未返回响应：{0}")]
    Reqwest(#[from] reqwest::Error),
    #[error("JSON 处理失败：{0}")]
    Json(#[from] serde_json::Error),
    #[error("文件操作失败：{0}")]
    Io(#[from] std::io::Error),
    #[error("CLI 参数无效：{0}")]
    Cli(#[from] clap::Error),
}

impl Error {
    pub fn api(status: StatusCode, message: impl Into<String>) -> Self {
        Self::Api {
            status,
            message: message.into(),
        }
    }

    pub fn message(message: impl Into<String>) -> Self {
        Self::Message(message.into())
    }

    pub fn status(&self) -> Option<StatusCode> {
        match self {
            Self::Api { status, .. } => Some(*status),
            _ => None,
        }
    }
}

impl From<http::Error> for Error {
    fn from(value: http::Error) -> Self {
        Self::Message(value.to_string())
    }
}
