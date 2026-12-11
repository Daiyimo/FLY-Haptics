use crate::error::{AppResult, Error};
use crate::fusion::{EngineRuntime, FusionClient};
use crate::models::{DS_TEST_EXECUTABLE, DsTestState};
use serde_json::{Value, json};
use std::net::SocketAddr;
use std::path::Path;
use std::process::Stdio;
use std::sync::Arc;
use tokio::process::Child;
use tokio::sync::Mutex;
use tokio::time::Duration;

struct DsSession {
    game_id: String,
    child: Option<Child>,
}

#[derive(Clone)]
pub struct DsTestSession {
    engine: EngineRuntime,
    client: FusionClient,
    inner: Arc<Mutex<DsSession>>,
}

impl DsTestSession {
    pub fn new(engine: EngineRuntime) -> Self {
        Self {
            client: engine.client(),
            engine,
            inner: Arc::new(Mutex::new(DsSession {
                game_id: String::new(),
                child: None,
            })),
        }
    }

    pub async fn state(&self) -> AppResult<DsTestState> {
        let mut inner = self.inner.lock().await;
        Ok(DsTestState {
            running: Self::running_locked(&mut inner)?,
            game_id: inner.game_id.clone(),
        })
    }

    fn running_locked(inner: &mut DsSession) -> AppResult<bool> {
        let Some(child) = inner.child.as_mut() else {
            return Ok(false);
        };
        if child.try_wait()?.is_some() {
            inner.child.take();
            return Ok(false);
        }
        Ok(true)
    }

    pub async fn start(&self) -> AppResult<()> {
        let mut inner = self.inner.lock().await;
        if Self::running_locked(&mut inner)? {
            return Ok(());
        }
        let address = self
            .engine
            .endpoint()
            .ok_or_else(|| Error::message("Fusion 引擎尚未就绪"))?;
        let driver: Value = self.client.get(address, "/api/xds/driver").await?;
        if driver.get("ready").and_then(Value::as_bool) != Some(true) {
            let reason = driver.get("reason").and_then(Value::as_str).unwrap_or("");
            return Err(Error::message(if reason.is_empty() {
                "USBip 驱动未就绪，请先在「驱动与设置」中检查".to_string()
            } else {
                format!("USBip 驱动未就绪：{reason}")
            }));
        }
        let link: Value = self.client.get(address, "/api/audio-link/state").await?;
        if link.get("workEnabled").and_then(Value::as_bool) != Some(true) {
            return Err(Error::message("请先在「触觉调节」启动触觉反馈"));
        }
        if link
            .pointer("/runtime/requestedMode")
            .and_then(Value::as_str)
            == Some("dualsense")
        {
            return Err(Error::message(
                "当前已有 DS 兼容游戏会话，可以直接测试该虚拟手柄",
            ));
        }
        let target = self.engine.dir().join(DS_TEST_EXECUTABLE);
        let launcher = std::env::current_exe()?;
        crate::bundle::copy_launcher(&launcher, &target)
            .map_err(|error| Error::message(format!("无法准备 DS 测试程序：{error}")))?;
        let game_id = self.configure_target(address, &target).await?;
        let mut command = tokio::process::Command::new(&target);
        command
            .arg("--ds-test-target")
            .kill_on_drop(true)
            .stdin(Stdio::null())
            .stdout(Stdio::null())
            .stderr(Stdio::null());
        crate::platform::hide_window(command.as_std_mut());
        let child = command
            .spawn()
            .map_err(|error| Error::message(format!("无法启动 DS 测试窗口：{error}")))?;
        inner.game_id = game_id;
        inner.child = Some(child);
        Ok(())
    }

    pub async fn stop(&self) {
        let mut inner = self.inner.lock().await;
        let Some(mut child) = inner.child.take() else {
            return;
        };
        let _ = child.kill().await;
        let _ = tokio::time::timeout(Duration::from_secs(4), child.wait()).await;
    }

    async fn configure_target(&self, address: SocketAddr, target: &Path) -> AppResult<String> {
        let catalog: Value = self
            .client
            .command(address, json!({"method": "GetManagedGames"}))
            .await?;
        let mut game_id = String::new();
        if let Some(games) = catalog.get("games").and_then(Value::as_array) {
            for game in games {
                let candidate = game.get("gameId").and_then(Value::as_str).unwrap_or("");
                if !candidate.starts_with("local.fly-haptics-ds-test-") {
                    continue;
                }
                let matches = game
                    .get("executables")
                    .and_then(Value::as_array)
                    .is_some_and(|executables| {
                        executables.iter().any(|executable| {
                            executable
                                .as_str()
                                .is_some_and(|name| name.eq_ignore_ascii_case(DS_TEST_EXECUTABLE))
                        })
                    });
                if matches {
                    game_id = candidate.to_string();
                    break;
                }
            }
        }
        if game_id.is_empty() {
            let created: Value = self
                .client
                .command(
                    address,
                    json!({
                        "method": "CreateGameFromExecutable",
                        "path": target,
                        "name": "FLY-Haptics DS 兼容测试",
                    }),
                )
                .await?;
            game_id = created
                .get("gameId")
                .and_then(Value::as_str)
                .unwrap_or("")
                .to_string();
        }
        if game_id.is_empty() {
            return Err(Error::message("Fusion 未返回 DS 测试档案 ID"));
        }
        self.client
            .command(
                address,
                json!({
                    "method": "SetManagedGameOptions",
                    "gameId": game_id,
                    "selectedMode": "dualsense",
                }),
            )
            .await?;
        Ok(game_id)
    }
}
