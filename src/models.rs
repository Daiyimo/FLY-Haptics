use serde::{Deserialize, Serialize};

pub const APP_NAME: &str = "FLY-Haptics";
pub const APP_VERSION: &str = env!("CARGO_PKG_VERSION");
pub const DEFAULT_PORT: u16 = 18831;
pub const DS_TEST_EXECUTABLE: &str = "FLY-Haptics-DS-Test.exe";

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct AppStatus {
    #[serde(rename = "app")]
    pub app: String,
    #[serde(rename = "version")]
    pub version: String,
    pub phase: String,
    pub message: String,
    #[serde(rename = "dataDir")]
    pub data_dir: String,
    #[serde(rename = "noDevice")]
    pub no_device: bool,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct DsTestState {
    pub running: bool,
    #[serde(rename = "gameId")]
    pub game_id: String,
}

#[derive(Debug, Clone, Serialize)]
pub struct ApiErrorBody {
    pub error: String,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum EnginePhase {
    Starting,
    Ready,
    Missing,
    Error,
}

impl EnginePhase {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Starting => "starting",
            Self::Ready => "ready",
            Self::Missing => "missing",
            Self::Error => "error",
        }
    }
}
