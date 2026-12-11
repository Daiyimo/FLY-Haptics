# FLY-Haptics Rust 架构

## 目标与边界

项目是 Windows x64 本地触觉控制台。Rust 负责启动、编排和 UI 接口；Fusion XHaptics 3.2 仍是第三方 C++ 引擎，通过本地 HTTP 和子进程方式使用，不在 Rust 侧重写其 DSP、HID 或 XDS 实现。

## 分层

```text
src/main.rs                  GUI 入口与 Tokio 运行时
  └─ app.rs                  CLI 校验、数据目录、服务生命周期、退出
      ├─ fusion/engine.rs    运行目录初始化、端口、子进程、日志、单实例锁
      ├─ fusion/client.rs    Fusion JSON API 客户端
      ├─ server/             Axum 路由与 HTTP 契约
      │   ├─ handlers.rs     静态资源、Host/Origin/CSRF 校验、本地端点
      │   ├─ proxy.rs         Fusion 反向代理
      │   ├─ routes.rs        Fusion 路由与允许方法表
      │   └─ mod.rs          Dashboard 与 ServerState
      ├─ bridge.rs           APEXtoDS 风格 seq/ACK 命令桥
      ├─ presets.rs          预设存储与乐观并发
      ├─ ds_test.rs          DS 测试会话进程
      ├─ assets.rs           web/ 嵌入
      └─ platform/           Windows API：托盘、ShellExecute、消息框、文件锁
```

## 状态所有权

- `EngineRuntime` 使用 `Arc<RwLock<EngineState>>` 保存阶段、消息、地址和 PID；子进程放在独立的 `Arc<Mutex<Option<Child>>>`，避免状态锁跨异步等待。
- `DsTestSession` 使用 `Arc<tokio::sync::Mutex<DsSession>>` 串行化启动、停止和状态查询。
- `PresetStore` 使用 `Arc<std::sync::Mutex<()>>` 保护读取、校验和原子替换；写盘使用同目录临时文件。
- `ServerState` 由 Axum 克隆，只包含可克隆句柄和客户端，不包含请求状态。

## HTTP 契约

- 所有 API 位于 `/api/`，静态资源位于其余路径。
- Host 必须等于监听地址；POST 必须携带 `X-Fly-Haptics: 1`，浏览器请求还受 Origin 校验。
- `/api/bridge` 接收 `{type, seq, payload}`，返回 `{type:"ack", payload:{forSeq, ok, error, data}}`。
- 业务接口除本地端点外统一代理到 Fusion；代理保留查询参数、状态码和响应头，移除 Origin、Referer 和逐跳头。

## 为什么拆分这些模块

- `fusion/` 独立于 HTTP 层，便于替换引擎或添加命令。
- `server/` 只负责传输与校验，不理解触觉业务。
- `bridge.rs` 是唯一的协议适配层，Fusion 字段变化不会扩散到路由和前端。
- `presets.rs` 与 `ds_test.rs` 是两类有独立并发和持久化需求的能力。
- `platform/` 隔离全部 Win32 调用，核心逻辑不依赖不安全代码。

## 后续维护入口

| 改动 | 入口 |
| --- | --- |
| 新增 Fusion 代理接口 | `server/routes.rs` |
| 新增桥接命令 | `bridge.rs` 的 `dispatch` 与 `commands` |
| 调整引擎启动参数 | `fusion/engine.rs` |
| 调整预设格式 | `presets.rs` |
| 调整托盘行为 | `platform/mod.rs` |
| 修改前端 | `web/`，无需改 Rust 路由 |
