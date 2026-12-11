use crate::error::{AppResult, Error};
use crate::fusion::client::FusionClient;
use crate::models::{APP_NAME, APP_VERSION, EnginePhase};
use serde_json::{Value, json};
use std::fs;
use std::io;
use std::net::{SocketAddr, TcpListener};
use std::path::{Path, PathBuf};
use std::process::Stdio;
use std::sync::{Arc, RwLock};
use tokio::process::Command;
use tokio::sync::Mutex;
use tokio::time::{Duration, sleep};

const FUSION_EXE: &str = "Fusion/x-haptic-engine-fusion.exe";
const KIT_NAME: &str = "Fusion-XHaptics-v3.2-Release-Windows-x64-20261123-all-formal";
const KIT_DIRECTORIES: [&str; 5] = ["Fusion", "XAudioSplit", "XDualSense", "config", "assets"];

struct EngineState {
    phase: EnginePhase,
    message: String,
    address: Option<SocketAddr>,
    pid: Option<u32>,
}

#[derive(Clone)]
pub struct EngineRuntime {
    dir: PathBuf,
    reference: Option<String>,
    no_device: bool,
    client: FusionClient,
    child: Arc<Mutex<Option<tokio::process::Child>>>,
    state: Arc<RwLock<EngineState>>,
}

impl EngineRuntime {
    pub fn new(dir: PathBuf, reference: Option<String>, no_device: bool) -> Self {
        Self {
            dir,
            reference,
            no_device,
            client: FusionClient::new(),
            child: Arc::new(Mutex::new(None)),
            state: Arc::new(RwLock::new(EngineState {
                phase: EnginePhase::Starting,
                message: String::new(),
                address: None,
                pid: None,
            })),
        }
    }

    pub fn dir(&self) -> &Path {
        &self.dir
    }

    pub fn status(&self) -> serde_json::Value {
        let state = self.state.read().expect("引擎状态锁失效");
        json!({
            "app": APP_NAME,
            "version": APP_VERSION,
            "phase": state.phase.as_str(),
            "message": state.message,
            "dataDir": self.dir,
            "noDevice": self.no_device,
        })
    }

    pub fn endpoint(&self) -> Option<SocketAddr> {
        self.state.read().expect("引擎状态锁失效").address
    }

    pub fn client(&self) -> FusionClient {
        self.client.clone()
    }

    fn report(&self, phase: EnginePhase, message: impl Into<String>) {
        let mut state = self.state.write().expect("引擎状态锁失效");
        state.phase = phase;
        state.message = message.into();
    }

    pub async fn start(&self, cancel: tokio::sync::watch::Receiver<bool>) {
        let _lock = match crate::platform::DataLock::new(&self.dir.join("runtime.lock")) {
            Ok(lock) => lock,
            Err(_) => {
                self.report(
                    EnginePhase::Error,
                    "运行目录已被占用或无法访问。请检查是否有另一个 FLY-Haptics 实例。",
                );
                return;
            }
        };
        let root = self.dir.join("runtime");
        if !has_kit(&root) {
            self.report(EnginePhase::Starting, "正在初始化 Fusion 运行目录");
            let seeded = initialize_kit(self.reference.as_deref(), &root).await;
            match seeded {
                Ok(true) => {}
                Ok(false) => {
                    self.report(
                        EnginePhase::Missing,
                        "未找到 Fusion 3.2 参考包。请将参考包放到程序旁的 runtime 文件夹，或以 --reference 指定路径。",
                    );
                    return;
                }
                Err(error) => {
                    self.report(EnginePhase::Error, format!("初始化失败：{error}"));
                    return;
                }
            }
        }
        if *cancel.borrow() {
            return;
        }
        let (address, port) = match available_ports() {
            Ok(ports) => ports,
            Err(error) => {
                self.report(EnginePhase::Error, error.to_string());
                return;
            }
        };
        let log_file = match fs::OpenOptions::new()
            .create(true)
            .truncate(true)
            .write(true)
            .open(self.dir.join("fusion.log"))
        {
            Ok(file) => file,
            Err(error) => {
                self.report(EnginePhase::Error, format!("无法打开 fusion.log：{error}"));
                return;
            }
        };
        let (stdout, stderr) = match (log_file.try_clone(), log_file.try_clone()) {
            (Ok(stdout), Ok(stderr)) => (stdout, stderr),
            _ => {
                self.report(EnginePhase::Error, "无法复制 fusion.log 句柄");
                return;
            }
        };
        let mut command = Command::new(root.join(FUSION_EXE));
        command
            .args([
                "--root",
                root.join("Fusion").to_str().expect("Fusion 路径不是 UTF-8"),
                "--config",
                root.join("config/processing/audio")
                    .to_str()
                    .expect("配置路径不是 UTF-8"),
                "--records-root",
                self.dir
                    .join("records")
                    .to_str()
                    .expect("记录路径不是 UTF-8"),
                "--port",
                &port.to_string(),
                "--no-browser",
                "--view",
                "release",
                "--embedded-audio",
                root.join("XAudioSplit/app")
                    .to_str()
                    .expect("音频路径不是 UTF-8"),
                root.join("config").to_str().expect("配置路径不是 UTF-8"),
                root.join("data/game_runtime")
                    .to_str()
                    .expect("运行数据路径不是 UTF-8"),
            ])
            .current_dir(&root)
            .stdout(Stdio::from(stdout))
            .stderr(Stdio::from(stderr));
        if self.no_device {
            command.arg("--no-device");
        }
        crate::platform::hide_window(command.as_std_mut());
        let child = match command.spawn() {
            Ok(child) => child,
            Err(error) => {
                self.report(EnginePhase::Error, format!("无法启动 Fusion 引擎：{error}"));
                return;
            }
        };
        let pid = child.id().expect("Fusion 子进程缺少 PID");
        {
            let mut state = self.state.write().expect("引擎状态锁失效");
            state.address = Some(address);
            state.pid = Some(pid);
        }
        *self.child.lock().await = Some(child);
        let mut ready = false;
        for _ in 0..60 {
            if *cancel.borrow() {
                return;
            }
            let exited = {
                let mut guard = self.child.lock().await;
                match guard.as_mut() {
                    Some(child) => child.try_wait().expect("查询 Fusion 进程失败").is_some(),
                    None => true,
                }
            };
            if exited {
                self.report(
                    EnginePhase::Error,
                    "Fusion 引擎已退出，请查看数据目录中的 fusion.log。",
                );
                return;
            }
            if owns_endpoint(self.client.clone(), address, pid).await {
                if let Err(error) = self.prepare_manual_session(address).await {
                    self.stop().await;
                    self.report(EnginePhase::Error, format!("无法初始化触觉会话：{error}"));
                    return;
                }
                self.report(EnginePhase::Ready, "Fusion 3.2 已就绪");
                ready = true;
                break;
            }
            sleep(Duration::from_millis(200)).await;
        }
        if !ready {
            self.stop().await;
            self.report(
                EnginePhase::Error,
                "Fusion 引擎启动超时，请查看数据目录中的 fusion.log。",
            );
            return;
        }
        loop {
            if *cancel.borrow() {
                return;
            }
            let exited = {
                let mut guard = self.child.lock().await;
                match guard.as_mut() {
                    Some(child) => child.try_wait().expect("查询 Fusion 进程失败").is_some(),
                    None => true,
                }
            };
            if exited {
                if !*cancel.borrow() {
                    self.report(
                        EnginePhase::Error,
                        "Fusion 引擎已退出，请查看数据目录中的 fusion.log。",
                    );
                }
                return;
            }
            sleep(Duration::from_millis(200)).await;
        }
    }

    async fn prepare_manual_session(&self, address: SocketAddr) -> AppResult<()> {
        let deadline = tokio::time::Instant::now() + Duration::from_secs(7);
        let mut last_error = Error::message("Fusion 音频服务尚未就绪");
        while tokio::time::Instant::now() < deadline {
            let link = self.client.get(address, "/api/audio-link/state").await?;
            if link.get("connected").and_then(serde_json::Value::as_bool) != Some(true) {
                sleep(Duration::from_millis(200)).await;
                continue;
            }
            if link.get("workEnabled").and_then(serde_json::Value::as_bool) == Some(false) {
                return Ok(());
            }
            let result = self
                .client
                .command(
                    address,
                    json!({
                        "method": "SetWorkEnabled",
                        "enabled": false,
                        "expectedRevision": link["revision"],
                        "gameSessionId": link["gameSessionId"],
                        "gameId": link["gameId"],
                    }),
                )
                .await;
            match result {
                Ok(_) => return Ok(()),
                Err(error) if error.status() == Some(reqwest::StatusCode::CONFLICT) => {
                    last_error = error;
                    sleep(Duration::from_millis(200)).await;
                }
                Err(error) => return Err(error),
            }
        }
        Err(last_error)
    }

    pub async fn stop(&self) {
        let (address, pid) = {
            let state = self.state.read().expect("引擎状态锁失效");
            (state.address, state.pid)
        };
        let (address, pid) = match (address, pid) {
            (Some(address), Some(pid)) => (address, pid),
            _ => return,
        };
        if owns_endpoint(self.client.clone(), address, pid).await {
            let _ = self
                .client
                .post(address, "/api/runtime/shutdown", &json!({}))
                .await;
        }
        let deadline = tokio::time::Instant::now() + Duration::from_secs(4);
        loop {
            let exited = {
                let mut child = self.child.lock().await;
                let Some(child) = child.as_mut() else {
                    return;
                };
                child.try_wait().expect("查询 Fusion 进程失败").is_some()
            };
            if exited {
                *self.child.lock().await = None;
                return;
            }
            if tokio::time::Instant::now() >= deadline {
                break;
            }
            sleep(Duration::from_millis(50)).await;
        }
        {
            let mut child = self.child.lock().await;
            let Some(child) = child.as_mut() else {
                return;
            };
            let _ = child.kill().await;
        }
        loop {
            let exited = {
                let mut child = self.child.lock().await;
                let Some(child) = child.as_mut() else {
                    return;
                };
                child.try_wait().expect("查询 Fusion 进程失败").is_some()
            };
            if exited {
                *self.child.lock().await = None;
                return;
            }
            sleep(Duration::from_millis(50)).await;
        }
    }
}

#[cfg(test)]
impl EngineRuntime {
    pub(crate) fn with_endpoint(address: SocketAddr) -> Self {
        let engine = Self::new(PathBuf::from("."), None, true);
        {
            let mut state = engine.state.write().expect("引擎状态锁失效");
            state.phase = EnginePhase::Ready;
            state.address = Some(address);
        }
        engine
    }
}

async fn owns_endpoint(client: FusionClient, address: SocketAddr, pid: u32) -> bool {
    match client.get(address, "/api/runtime/hosting").await {
        Ok(value) => {
            value.get("embedded").and_then(Value::as_bool) == Some(true)
                && value
                    .get("nativeProcessId")
                    .and_then(Value::as_u64)
                    .is_some_and(|value| value == u64::from(pid))
        }
        Err(_) => false,
    }
}

pub fn has_kit(dir: &Path) -> bool {
    [
        dir.join(FUSION_EXE),
        dir.join("config/layout.json"),
        dir.join("XAudioSplit/app/GameAudio.Service.dll"),
    ]
    .iter()
    .all(|path| path.is_file())
}

pub fn find_kit(reference: Option<&str>) -> Option<PathBuf> {
    let mut candidates = Vec::new();
    if let Some(reference) = reference {
        candidates.push(PathBuf::from(reference));
    }
    if let (Ok(executable), Ok(cwd)) = (std::env::current_exe(), std::env::current_dir()) {
        for location in [executable.parent().unwrap_or(&executable), &cwd] {
            candidates.push(location.join("runtime"));
            for base in [
                location.parent().unwrap_or(location),
                location.parent().and_then(Path::parent).unwrap_or(location),
            ] {
                candidates.push(base.join("BT-Haptics-reference").join(KIT_NAME));
            }
        }
    }
    candidates
        .into_iter()
        .find(|candidate| !candidate.as_os_str().is_empty() && has_kit(candidate))
        .and_then(|candidate| std::path::absolute(candidate).ok())
}

async fn initialize_kit(reference: Option<&str>, root: &Path) -> io::Result<bool> {
    if reference.is_none() {
        let target = root.to_owned();
        if tokio::task::spawn_blocking(move || crate::bundle::install(&target)).await?? {
            return Ok(true);
        }
    }
    let Some(source) = find_kit(reference) else {
        return Ok(false);
    };
    seed_kit(&source, root).await?;
    Ok(true)
}

async fn seed_kit(source: &Path, target: &Path) -> io::Result<()> {
    let parent = target
        .parent()
        .ok_or_else(|| io::Error::new(io::ErrorKind::InvalidInput, "Fusion 运行目录缺少父路径"))?;
    let stage = tempfile::Builder::new()
        .prefix("fusion-stage-")
        .tempdir_in(parent)?;
    let stage_path = stage.path().to_path_buf();
    for name in KIT_DIRECTORIES {
        copy_tree(&source.join(name), &stage_path.join(name))?;
    }
    fs::rename(&stage_path, target)?;
    drop(stage);
    Ok(())
}

fn copy_tree(source: &Path, target: &Path) -> io::Result<()> {
    fs::create_dir_all(target)?;
    for entry in fs::read_dir(source)? {
        let entry = entry?;
        let file_type = entry.file_type()?;
        if file_type.is_symlink() {
            return Err(io::Error::new(
                io::ErrorKind::Unsupported,
                format!("参考包含不受支持的链接：{}", entry.path().display()),
            ));
        }
        let destination = target.join(entry.file_name());
        if entry.path().file_name().is_some_and(|name| {
            name == "storage.local.json" || name.to_string_lossy().ends_with(".migrated.bak")
        }) {
            continue;
        }
        if file_type.is_dir() {
            copy_tree(&entry.path(), &destination)?;
        } else if file_type.is_file() {
            fs::copy(entry.path(), destination)?;
        } else {
            return Err(io::Error::new(
                io::ErrorKind::Unsupported,
                format!("参考包含不受支持的文件：{}", entry.path().display()),
            ));
        }
    }
    Ok(())
}

pub fn available_ports() -> AppResult<(SocketAddr, u16)> {
    let mut last_error = None;
    for _ in 0..10 {
        let first = match TcpListener::bind("127.0.0.1:0") {
            Ok(listener) => listener,
            Err(error) => return Err(Error::from(error)),
        };
        let port = first.local_addr()?.port();
        if port == u16::MAX {
            drop(first);
            continue;
        }
        let second = TcpListener::bind(("127.0.0.1", port + 1));
        drop(first);
        match second {
            Ok(listener) => {
                drop(listener);
                return Ok((SocketAddr::from(([127, 0, 0, 1], port)), port));
            }
            Err(error) => last_error = Some(error),
        }
    }
    Err(Error::message(format!(
        "找不到可用的 Fusion 本地端口：{}",
        last_error
            .map(|error| error.to_string())
            .unwrap_or_else(|| "端口检查失败".to_string())
    )))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn available_ports_are_adjacent() {
        let (address, port) = available_ports().unwrap();
        assert_eq!(address.port(), port);
        assert_eq!(address.ip(), std::net::IpAddr::from([127, 0, 0, 1]));
    }

    #[test]
    fn has_kit_checks_required_files() {
        let dir = tempfile::tempdir().unwrap();
        assert!(!has_kit(dir.path()));
        for relative in [
            FUSION_EXE,
            "config/layout.json",
            "XAudioSplit/app/GameAudio.Service.dll",
        ] {
            let path = dir.path().join(relative);
            fs::create_dir_all(path.parent().unwrap()).unwrap();
            fs::write(&path, b"test").unwrap();
        }
        assert!(has_kit(dir.path()));
    }
}
