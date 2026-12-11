use crate::error::{AppResult, Error};
use crate::fusion::{EngineRuntime, FusionClient};
use crate::models::APP_VERSION;
use serde::{Deserialize, Serialize};
use serde_json::{Map, Value, json};

const PROTOCOL_VERSION: u64 = 1;
const ACK_TIMEOUT_MS: u64 = 3000;

#[derive(Debug, Deserialize)]
pub struct Envelope {
    #[serde(rename = "type")]
    kind: String,
    seq: i64,
    #[serde(default)]
    payload: Option<Value>,
}

#[derive(Debug, Clone, Serialize)]
struct BridgeCommand {
    #[serde(rename = "type")]
    kind: String,
    supported: bool,
    description: &'static str,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    fields: Vec<&'static str>,
}

#[derive(Debug, Clone, Serialize)]
struct BridgeDevice {
    id: String,
    label: String,
}

#[derive(Debug, Serialize)]
pub struct Capabilities {
    #[serde(rename = "protocolVersion")]
    protocol_version: u64,
    #[serde(rename = "ackTimeoutMs")]
    ack_timeout_ms: u64,
    app: &'static str,
    version: &'static str,
    #[serde(rename = "enginePhase")]
    engine_phase: String,
    #[serde(rename = "engineReady")]
    engine_ready: bool,
    commands: Vec<BridgeCommand>,
}

#[derive(Clone)]
pub struct BridgeRuntime {
    engine: EngineRuntime,
    client: FusionClient,
}

impl BridgeRuntime {
    pub fn new(engine: EngineRuntime) -> Self {
        Self {
            client: engine.client(),
            engine,
        }
    }

    pub fn capabilities(&self) -> Capabilities {
        let status = self.engine.status();
        let phase = status
            .get("phase")
            .and_then(Value::as_str)
            .unwrap_or("starting");
        Capabilities {
            protocol_version: PROTOCOL_VERSION,
            ack_timeout_ms: ACK_TIMEOUT_MS,
            app: "FLY-Haptics",
            version: APP_VERSION,
            engine_phase: phase.to_string(),
            engine_ready: phase == "ready",
            commands: commands(),
        }
    }

    pub async fn handle(&self, envelope: Envelope) -> AppResult<Value> {
        if envelope.seq <= 0 || envelope.kind.trim().is_empty() {
            return Err(Error::api(
                axum::http::StatusCode::BAD_REQUEST,
                "桥接请求需要正的 seq 和非空 type",
            ));
        }
        let payload = envelope.payload.unwrap_or(Value::Null);
        let object = payload.as_object().ok_or_else(|| {
            Error::api(
                axum::http::StatusCode::BAD_REQUEST,
                "桥接 payload 必须是对象",
            )
        })?;
        let data = self.dispatch(&envelope.kind, object).await;
        match data {
            Ok(data) => Ok(json!({
                "type": "ack",
                "payload": {
                    "forSeq": envelope.seq,
                    "ok": true,
                    "error": "",
                    "data": data,
                },
            })),
            Err(error) => Ok(json!({
                "type": "ack",
                "payload": {
                    "forSeq": envelope.seq,
                    "ok": false,
                    "error": error.to_string(),
                    "data": null,
                },
            })),
        }
    }

    async fn dispatch(&self, command: &str, payload: &Map<String, Value>) -> AppResult<Value> {
        match command {
            "hello" => {
                let capabilities = self.capabilities();
                Ok(json!({
                    "appVersion": APP_VERSION,
                    "protocolVersion": capabilities.protocol_version,
                    "ackTimeoutMs": capabilities.ack_timeout_ms,
                    "enginePhase": capabilities.engine_phase,
                    "engineReady": capabilities.engine_ready,
                }))
            }
            "state" => {
                let address = self.engine.endpoint().ok_or_else(unavailable)?;
                self.client.get(address, "/api/audio-link/state").await
            }
            "snapshot" | "enumDevices" => self.enumerate_devices().await,
            "setMonitor" => {
                let point = string(payload, "point")?;
                let device_id = string(payload, "deviceId")?;
                if !point.is_empty() && point != "off" {
                    return Err(Error::message(format!(
                        "Fusion 不支持监听点 \"{point}\"，仅支持 off"
                    )));
                }
                self.select_device(&device_id).await?;
                let address = self.engine.endpoint().ok_or_else(unavailable)?;
                self.client
                    .post(
                        address,
                        "/api/audio-link/device",
                        &json!({"key": device_id}),
                    )
                    .await?;
                Ok(json!({"deviceId": device_id, "point": "off"}))
            }
            "setSpeaker" => {
                let enabled = optional_bool(payload, "enabled")?;
                let device_id = string(payload, "deviceId")?;
                let gain = optional_number(payload, "gain")?;
                if enabled != Some(true) {
                    return Err(Error::message(
                        "Fusion 不支持关闭扬声器映射，请使用系统音频开关",
                    ));
                }
                if gain.is_some_and(|gain| gain != 1.0) {
                    return Err(Error::message("Fusion 不支持扬声器额外增益，仅支持 1.00"));
                }
                self.select_device(&device_id).await?;
                let address = self.engine.endpoint().ok_or_else(unavailable)?;
                self.client
                    .post(
                        address,
                        "/api/audio-link/device",
                        &json!({"key": device_id}),
                    )
                    .await?;
                Ok(json!({"enabled": true, "deviceId": device_id, "gain": 1}))
            }
            "setGain" => {
                let profile = string(payload, "gainProfile")?;
                let value = optional_number(payload, "value")?;
                let gain_db = gain_db(value)?;
                if !profile.is_empty() {
                    return Err(Error::message(
                        "Fusion 的 DSP 方案请通过 /api/user/profile 设置",
                    ));
                }
                let address = self.engine.endpoint().ok_or_else(unavailable)?;
                self.client
                    .post(
                        address,
                        "/api/motors",
                        &json!({"gripOutputGainDb": gain_db}),
                    )
                    .await?;
                Ok(json!({"gainDb": gain_db}))
            }
            "setTriggerGain" => {
                let gain_db = gain_db(optional_number(payload, "value")?)?;
                let address = self.engine.endpoint().ok_or_else(unavailable)?;
                self.client
                    .post(
                        address,
                        "/api/motors",
                        &json!({"triggerOutputGainDb": gain_db}),
                    )
                    .await?;
                Ok(json!({"gainDb": gain_db}))
            }
            "start" => {
                let profile = string(payload, "gainProfile")?;
                let point = string(payload, "monitorPoint")?;
                let monitor_device = string(payload, "monitorDeviceId")?;
                if !profile.is_empty() {
                    return Err(Error::message(
                        "Fusion 的 DSP 方案请通过 /api/user/profile 设置",
                    ));
                }
                if !point.is_empty() && point != "off" {
                    return Err(Error::message(format!(
                        "Fusion 不支持监听点 \"{point}\"，仅支持 off"
                    )));
                }
                let mut motors = Map::new();
                if let Some(value) = optional_number(payload, "gain")? {
                    motors.insert("gripOutputGainDb".to_string(), json!(gain_db(Some(value))?));
                }
                if let Some(value) = optional_number(payload, "triggerGain")? {
                    motors.insert(
                        "triggerOutputGainDb".to_string(),
                        json!(gain_db(Some(value))?),
                    );
                }
                if !motors.is_empty() {
                    let address = self.engine.endpoint().ok_or_else(unavailable)?;
                    self.client
                        .post(address, "/api/motors", &Value::Object(motors))
                        .await?;
                }
                if !monitor_device.is_empty() {
                    self.select_device(&monitor_device).await?;
                    let address = self.engine.endpoint().ok_or_else(unavailable)?;
                    self.client
                        .post(
                            address,
                            "/api/audio-link/device",
                            &json!({"key": monitor_device}),
                        )
                        .await?;
                }
                self.set_work_enabled(true).await
            }
            "stop" => self.set_work_enabled(false).await,
            _ => Err(Error::message(format!("不支持的命令 \"{command}\""))),
        }
    }

    async fn enumerate_devices(&self) -> AppResult<Value> {
        let address = self.engine.endpoint().ok_or_else(unavailable)?;
        let state: Value = self.client.get(address, "/api/audio-link/state").await?;
        let mut items = vec![BridgeDevice {
            id: String::new(),
            label: "默认播放设备".to_string(),
        }];
        if let Some(devices) = state
            .pointer("/physicalDevice/devices")
            .and_then(Value::as_array)
        {
            for device in devices {
                let (Some(id), Some(label)) = (
                    device.get("key").and_then(Value::as_str),
                    device.get("name").and_then(Value::as_str),
                ) else {
                    continue;
                };
                if !id.is_empty() {
                    items.push(BridgeDevice {
                        id: id.to_string(),
                        label: label.to_string(),
                    });
                }
            }
        }
        Ok(json!({"items": items}))
    }

    async fn select_device(&self, key: &str) -> AppResult<()> {
        if key.is_empty() {
            return Ok(());
        }
        let address = self.engine.endpoint().ok_or_else(unavailable)?;
        let state: Value = self.client.get(address, "/api/audio-link/state").await?;
        let found = state
            .pointer("/physicalDevice/devices")
            .and_then(Value::as_array)
            .is_some_and(|devices| {
                devices
                    .iter()
                    .any(|device| device.get("key").and_then(Value::as_str) == Some(key))
            });
        if found {
            Ok(())
        } else {
            Err(Error::message(format!("输出设备 \"{key}\" 已不可用")))
        }
    }

    async fn set_work_enabled(&self, enabled: bool) -> AppResult<Value> {
        let address = self.engine.endpoint().ok_or_else(unavailable)?;
        let state: Value = self.client.get(address, "/api/audio-link/state").await?;
        let mut command = json!({
            "method": "SetWorkEnabled",
            "enabled": enabled,
            "expectedRevision": state.get("revision").and_then(Value::as_u64).unwrap_or(0),
        });
        if let Some(value) = state.get("gameSessionId").and_then(Value::as_str) {
            command["gameSessionId"] = json!(value);
        }
        if let Some(value) = state.get("gameId").and_then(Value::as_str) {
            command["gameId"] = json!(value);
        }
        self.client.command(address, command).await?;
        Ok(json!({"enabled": enabled}))
    }
}

fn unavailable() -> Error {
    Error::message("Fusion 引擎尚未就绪")
}

fn string(payload: &Map<String, Value>, key: &str) -> AppResult<String> {
    match payload.get(key) {
        None | Some(Value::Null) => Ok(String::new()),
        Some(Value::String(value)) => Ok(value.clone()),
        Some(_) => Err(Error::message(format!("命令参数 {key} 必须是字符串"))),
    }
}

fn optional_bool(payload: &Map<String, Value>, key: &str) -> AppResult<Option<bool>> {
    match payload.get(key) {
        None | Some(Value::Null) => Ok(None),
        Some(Value::Bool(value)) => Ok(Some(*value)),
        Some(_) => Err(Error::message(format!("命令参数 {key} 必须是布尔值"))),
    }
}

fn optional_number(payload: &Map<String, Value>, key: &str) -> AppResult<Option<f64>> {
    match payload.get(key) {
        None | Some(Value::Null) => Ok(None),
        Some(Value::Number(value)) => value
            .as_f64()
            .map(Some)
            .ok_or_else(|| Error::message(format!("命令参数 {key} 必须是有限数字"))),
        Some(_) => Err(Error::message(format!("命令参数 {key} 必须是数字"))),
    }
}

fn gain_db(value: Option<f64>) -> AppResult<f64> {
    let value = value.ok_or_else(|| Error::message("增益 value 必须是 0 到 2 之间的线性比例"))?;
    if !value.is_finite() || !(0.0..=2.0).contains(&value) {
        return Err(Error::message("增益 value 必须是 0 到 2 之间的线性比例"));
    }
    if value == 0.0 {
        return Ok(-24.0);
    }
    Ok(20.0 * value.log10().clamp(-24.0 / 20.0, 18.0 / 20.0))
}

fn commands() -> Vec<BridgeCommand> {
    let mut commands = vec![
        BridgeCommand {
            kind: "hello".to_string(),
            supported: true,
            description: "读取桥接版本和引擎状态",
            fields: vec!["uiVersion"],
        },
        BridgeCommand {
            kind: "state".to_string(),
            supported: true,
            description: "读取 Fusion 会话状态",
            fields: vec![],
        },
        BridgeCommand {
            kind: "snapshot".to_string(),
            supported: true,
            description: "读取输出设备快照",
            fields: vec![],
        },
        BridgeCommand {
            kind: "enumDevices".to_string(),
            supported: true,
            description: "枚举输出设备",
            fields: vec![],
        },
        BridgeCommand {
            kind: "setMonitor".to_string(),
            supported: true,
            description: "选择默认输出设备（仅 off 监听点）",
            fields: vec!["point", "deviceId"],
        },
        BridgeCommand {
            kind: "setSpeaker".to_string(),
            supported: true,
            description: "选择输出设备（不支持关闭或额外增益）",
            fields: vec!["enabled", "deviceId", "gain"],
        },
        BridgeCommand {
            kind: "setGain".to_string(),
            supported: true,
            description: "设置左握把线性增益",
            fields: vec!["value", "gainProfile"],
        },
        BridgeCommand {
            kind: "setTriggerGain".to_string(),
            supported: true,
            description: "设置扳机线性增益",
            fields: vec!["value"],
        },
        BridgeCommand {
            kind: "start".to_string(),
            supported: true,
            description: "开启触觉会话",
            fields: vec![
                "gain",
                "triggerGain",
                "monitorDeviceId",
                "monitorPoint",
                "gainProfile",
            ],
        },
        BridgeCommand {
            kind: "stop".to_string(),
            supported: true,
            description: "暂停触觉会话",
            fields: vec![],
        },
    ];
    for kind in [
        "setMicrophone",
        "enumMicrophones",
        "setAxisCalibration",
        "setLed",
        "setPhysicalController",
        "setVirtualController",
        "setSteamSwitchRumble",
        "setShortcutView",
        "getLinkShortcuts",
        "saveLinkShortcut",
        "setControllerMonitor",
        "setAutoFrontRange",
        "setRestoreOfficialEngine",
        "setGainMemory",
        "setAutoStart",
        "setLanguage",
        "windowCtl",
        "openExternal",
        "openLogFolder",
        "installDrivers",
        "uninstallDriver",
        "rebootSystem",
        "guardAction",
        "logFileOnly",
    ] {
        commands.push(BridgeCommand {
            kind: kind.to_string(),
            supported: false,
            description: "Fusion 当前接口不支持",
            fields: vec![],
        });
    }
    commands
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::fusion::EngineRuntime;
    use std::sync::Arc;
    use tokio::io::{AsyncReadExt, AsyncWriteExt};

    fn envelope(kind: &str, seq: i64, payload: Value) -> Envelope {
        Envelope {
            kind: kind.to_string(),
            seq,
            payload: Some(payload),
        }
    }

    #[test]
    fn gain_db_maps_linear_range() {
        assert_eq!(gain_db(Some(0.0)).unwrap(), -24.0);
        assert!((gain_db(Some(0.5)).unwrap() + 6.020599913279624).abs() < 1e-9);
        assert!((gain_db(Some(2.0)).unwrap() - 6.020599913279624).abs() < 1e-9);
        assert!(gain_db(Some(2.1)).is_err());
        assert!(gain_db(Some(f64::NAN)).is_err());
    }

    #[tokio::test]
    async fn capabilities_list_supported_commands() {
        let engine = EngineRuntime::with_endpoint("127.0.0.1:9".parse().unwrap());
        let bridge = BridgeRuntime::new(engine);
        let capabilities = bridge.capabilities();
        assert_eq!(capabilities.protocol_version, 1);
        assert_eq!(
            capabilities
                .commands
                .iter()
                .filter(|command| command.supported)
                .count(),
            10
        );
    }

    #[tokio::test]
    async fn hello_returns_ack_without_fusion() {
        let engine = EngineRuntime::with_endpoint("127.0.0.1:9".parse().unwrap());
        let bridge = BridgeRuntime::new(engine);
        let ack = bridge
            .handle(envelope("hello", 7, json!({"uiVersion": 7})))
            .await
            .unwrap();
        assert_eq!(ack["type"], "ack");
        assert_eq!(ack["payload"]["forSeq"], 7);
        assert_eq!(ack["payload"]["ok"], true);
    }

    #[tokio::test]
    async fn invalid_payload_is_rejected() {
        let engine = EngineRuntime::with_endpoint("127.0.0.1:9".parse().unwrap());
        let bridge = BridgeRuntime::new(engine);
        let error = bridge
            .handle(envelope("hello", 1, json!([])))
            .await
            .unwrap_err();
        assert_eq!(error.status().unwrap().as_u16(), 400);
    }

    #[tokio::test]
    async fn gain_and_work_commands_map_to_fusion() {
        let commands = Arc::new(std::sync::Mutex::new(Vec::new()));
        let recorded = commands.clone();
        let backend = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let address = backend.local_addr().unwrap();
        let task = tokio::spawn(async move {
            loop {
                let (mut stream, _) = backend.accept().await.unwrap();
                let request = read_http_request(&mut stream).await;
                recorded.lock().unwrap().push(request);
                let body = b"{\"ok\":true}";
                let _ = stream.write_all(b"HTTP/1.1 200 OK\r\nContent-Type: application/json\r\nContent-Length: 11\r\nConnection: close\r\n\r\n").await;
                let _ = stream.write_all(body).await;
            }
        });
        let engine = EngineRuntime::with_endpoint(address);
        let bridge = BridgeRuntime::new(engine);
        let ack = bridge
            .handle(envelope("setGain", 1, json!({"value": 0.5})))
            .await
            .unwrap();
        assert_eq!(ack["payload"]["ok"], true);
        bridge
            .handle(envelope("start", 2, json!({"gain": 1, "triggerGain": 2})))
            .await
            .unwrap();
        bridge.handle(envelope("stop", 3, json!({}))).await.unwrap();
        task.abort();
        let recorded = commands.lock().unwrap();
        assert_eq!(recorded.len(), 6);
        assert!(String::from_utf8_lossy(&recorded[1]).contains("gripOutputGainDb"));
        assert!(String::from_utf8_lossy(&recorded[3]).contains("SetWorkEnabled"));
        assert!(String::from_utf8_lossy(&recorded[5]).contains("\"enabled\":false"));
    }

    async fn read_http_request(stream: &mut tokio::net::TcpStream) -> Vec<u8> {
        let mut buffer = Vec::new();
        let mut chunk = [0_u8; 4096];
        let mut content_length = 0;
        loop {
            let read = stream.read(&mut chunk).await.unwrap();
            assert!(read > 0);
            buffer.extend_from_slice(&chunk[..read]);
            let header_end = buffer.windows(4).position(|window| window == b"\r\n\r\n");
            let Some(header_end) = header_end else {
                continue;
            };
            let headers = String::from_utf8_lossy(&buffer[..header_end]);
            for line in headers.lines() {
                let lower = line.to_ascii_lowercase();
                if let Some(value) = lower.strip_prefix("content-length:") {
                    content_length = value.trim().parse::<usize>().unwrap_or(0);
                    break;
                }
            }
            if buffer.len() >= header_end + 4 + content_length {
                return buffer[header_end + 4..header_end + 4 + content_length].to_vec();
            }
        }
    }
}
