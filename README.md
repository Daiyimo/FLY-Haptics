# FLY-Haptics

飞智八爪鱼 6 Pro 的 Windows x64 本地触觉控制台，集成 Fusion XHaptics 3.2，提供网页界面、系统托盘、四路震动调节、DualSense 兼容、预设管理和手柄测试。

## 启动

1. 双击 `FLY-Haptics.exe`。
2. 连接手柄并切换到 PC/XInput 模式。
3. 打开 <http://127.0.0.1:18831/release/>。
4. 点击「启动触觉反馈」。

关闭网页后服务仍在托盘运行。

## 功能

- 左右握把、左右扳机四路 VCM 增益与开关
- 音频触觉、离线试调和游戏配置
- GPack 导入与增强音轨
- DualSense 兼容和独立测试会话
- 预设保存、载入与 JSON 导入导出
- 按键、扳机、摇杆和震动测试
- USB/IP 检查、登录启动、本地录制和运行诊断

## 常用参数

| 参数 | 说明 |
| --- | --- |
| `--port 18832` | 修改本地端口 |
| `--reference <目录>` | 指定 Fusion 3.2 参考包 |
| `--data-dir <目录>` | 指定数据目录 |
| `--no-browser` | 启动后不打开浏览器 |
| `--startup` | 随 Windows 登录启动 |
| `--no-device --no-tray` | 禁用手柄并隐藏托盘 |

默认数据目录：`%LOCALAPPDATA%\FLY-Haptics`。

## 构建

需要 Rust、Visual Studio 2022 Build Tools 和 Fusion XHaptics 3.2 参考包。

```powershell
.\tools\build.ps1
```

开发检查：

```powershell
cargo fmt --check
cargo clippy --all-targets -- -D warnings
cargo test
```

## 项目结构

- `src/`：Rust 服务、Fusion 集成、托盘和接口
- `web/`：网页界面
- `tools/`：构建脚本与图标资源
- `ARCHITECTURE.md`：架构说明

## 说明

FLY-Haptics 是独立社区项目。真实震动、游戏采集和 DS 切换恢复需要结合手柄、固件及目标游戏验收。

根目录 EXE 使用 Git LFS 管理，克隆后可执行：

```bash
git lfs pull
```
