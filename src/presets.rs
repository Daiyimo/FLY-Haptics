use crate::error::{AppResult, Error};
use rand::RngCore;
use serde::{Deserialize, Serialize};
use std::fs;
use std::path::PathBuf;
use std::sync::{Arc, Mutex};

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct NamedPreset {
    pub id: String,
    pub name: String,
    #[serde(default)]
    pub profile: serde_json::Value,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct PresetList {
    #[serde(default = "zero_revision")]
    pub revision: u64,
    #[serde(default = "empty_presets")]
    pub presets: Vec<NamedPreset>,
}

#[derive(Debug, Deserialize)]
pub struct PresetChange {
    #[serde(default)]
    pub id: String,
    #[serde(default)]
    pub name: String,
    #[serde(default)]
    pub profile: serde_json::Value,
    pub action: String,
    #[serde(default = "zero_revision")]
    pub revision: u64,
}

#[derive(Clone)]
pub struct PresetStore {
    path: PathBuf,
    mutex: Arc<Mutex<()>>,
}

impl PresetStore {
    pub fn new(path: PathBuf) -> Self {
        Self {
            path,
            mutex: Arc::new(Mutex::new(())),
        }
    }

    pub fn list(&self) -> AppResult<PresetList> {
        let _guard = self
            .mutex
            .lock()
            .map_err(|_| Error::message("预设锁失效"))?;
        self.read()
    }

    pub fn apply(&self, change: PresetChange) -> AppResult<PresetList> {
        let _guard = self
            .mutex
            .lock()
            .map_err(|_| Error::message("预设锁失效"))?;
        let mut list = self.read()?;
        if change.revision != list.revision {
            return Err(Error::api(
                axum::http::StatusCode::CONFLICT,
                "预设已在另一个窗口修改，请重新加载",
            ));
        }
        let name = change.name.trim().to_string();
        let valid_name = !name.is_empty() && name.chars().count() <= 64;
        let index = list
            .presets
            .iter()
            .position(|preset| preset.id == change.id);
        match change.action.as_str() {
            "create" => {
                let schema_version = change
                    .profile
                    .get("schemaVersion")
                    .and_then(serde_json::Value::as_i64);
                if !valid_name || list.presets.len() >= 64 || schema_version != Some(2) {
                    return Err(Error::api(
                        axum::http::StatusCode::BAD_REQUEST,
                        "请使用 1 到 64 个字符的名称和 Fusion v2 配置。最多保存 64 项预设。",
                    ));
                }
                let mut random = [0_u8; 12];
                rand::rng().fill_bytes(&mut random);
                let id = random.iter().map(|byte| format!("{byte:02x}")).collect();
                list.presets.push(NamedPreset {
                    id,
                    name,
                    profile: change.profile,
                });
            }
            "rename" => {
                let Some(index) = index else {
                    return Err(Error::api(
                        axum::http::StatusCode::BAD_REQUEST,
                        "预设不存在或名称无效",
                    ));
                };
                if !valid_name {
                    return Err(Error::api(
                        axum::http::StatusCode::BAD_REQUEST,
                        "预设不存在或名称无效",
                    ));
                }
                list.presets[index].name = name;
            }
            "delete" => {
                let Some(index) = index else {
                    return Err(Error::api(axum::http::StatusCode::NOT_FOUND, "预设不存在"));
                };
                list.presets.remove(index);
            }
            _ => {
                return Err(Error::api(
                    axum::http::StatusCode::BAD_REQUEST,
                    "预设操作无效",
                ));
            }
        }
        list.revision += 1;
        self.save(&list)?;
        Ok(list)
    }

    fn read(&self) -> AppResult<PresetList> {
        match fs::read_to_string(&self.path) {
            Ok(data) => Ok(serde_json::from_str(&data)?),
            Err(error) if error.kind() == std::io::ErrorKind::NotFound => Ok(PresetList {
                revision: 0,
                presets: Vec::new(),
            }),
            Err(error) => Err(Error::api(
                axum::http::StatusCode::INTERNAL_SERVER_ERROR,
                format!("无法读取预设文件 presets.json：{error}"),
            )),
        }
    }

    fn save(&self, list: &PresetList) -> AppResult<()> {
        let parent = self
            .path
            .parent()
            .ok_or_else(|| Error::message("预设路径缺少父目录"))?;
        let mut temp = tempfile::NamedTempFile::new_in(parent).map_err(|error| {
            Error::api(
                axum::http::StatusCode::INTERNAL_SERVER_ERROR,
                format!("无法创建预设临时文件：{error}"),
            )
        })?;
        serde_json::to_writer(&mut temp, list).map_err(|error| {
            Error::api(
                axum::http::StatusCode::INTERNAL_SERVER_ERROR,
                format!("无法写入预设文件：{error}"),
            )
        })?;
        temp.persist(&self.path).map_err(|error| {
            Error::api(
                axum::http::StatusCode::INTERNAL_SERVER_ERROR,
                format!("无法保存预设文件 presets.json：{error}"),
            )
        })?;
        Ok(())
    }
}

fn zero_revision() -> u64 {
    0
}

fn empty_presets() -> Vec<NamedPreset> {
    Vec::new()
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::{Value, json};

    fn change(action: &str, revision: u64, id: &str, name: &str, profile: Value) -> PresetChange {
        PresetChange {
            id: id.to_string(),
            name: name.to_string(),
            profile,
            action: action.to_string(),
            revision,
        }
    }

    #[test]
    fn preset_lifecycle_and_revision_conflict() {
        let dir = tempfile::tempdir().unwrap();
        let store = PresetStore::new(dir.path().join("presets.json"));
        assert_eq!(store.list().unwrap().presets.len(), 0);
        let profile = json!({"schemaVersion": 2, "grip": {"mix": {"grip": {}}}});
        let list = store
            .apply(
                serde_json::from_value(
                    json!({"action":"create", "revision":0, "name":"默认", "profile":profile}),
                )
                .unwrap(),
            )
            .unwrap();
        assert_eq!(list.revision, 1);
        let id = list.presets[0].id.clone();
        let error = store
            .apply(change("rename", 0, &id, "改名", json!({})))
            .unwrap_err();
        assert_eq!(error.status().unwrap().as_u16(), 409);
        let list = store
            .apply(change("rename", 1, &id, "改名", json!({})))
            .unwrap();
        assert_eq!(list.presets[0].name, "改名");
        let list = store
            .apply(
                serde_json::from_value(json!({"action":"delete", "revision":2, "id":id})).unwrap(),
            )
            .unwrap();
        assert!(list.presets.is_empty());
        assert_eq!(list.revision, 3);
    }

    #[test]
    fn preset_validates_name_and_schema() {
        let dir = tempfile::tempdir().unwrap();
        let store = PresetStore::new(dir.path().join("presets.json"));
        let error = store
            .apply(change("create", 0, "", " ", json!({"schemaVersion": 2})))
            .unwrap_err();
        assert_eq!(error.status().unwrap().as_u16(), 400);
        let error = store
            .apply(change("create", 0, "", "名称", json!({"schemaVersion": 1})))
            .unwrap_err();
        assert_eq!(error.status().unwrap().as_u16(), 400);
    }
}
