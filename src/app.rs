use crate::cli::Cli;
use crate::error::{AppResult, Error};
use crate::fusion::EngineRuntime;
use crate::models::APP_NAME;
use crate::platform;
use crate::server::Dashboard;
use axum::http::StatusCode;
use serde_json::Value;
use std::net::SocketAddr;
use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::Duration;
use tokio::net::TcpListener;
use tokio::signal;
use tokio::sync::watch;

pub async fn run(cli: Cli) -> AppResult<()> {
    cli.validate()?;
    let data_dir = resolve_data_dir(cli.data_dir.as_deref())?;
    std::fs::create_dir_all(&data_dir)?;
    let port = cli.resolved_port();
    let open_browser = !cli.no_browser && !cli.startup;
    let address = SocketAddr::from(([127, 0, 0, 1], port));
    let page = format!("http://{address}/release/");
    let listener = match TcpListener::bind(address).await {
        Ok(listener) => listener,
        Err(_) => {
            let own = is_own_instance(address).await.unwrap_or(false);
            if own {
                if open_browser {
                    let _ = platform::open_browser(&page);
                }
                return Ok(());
            }
            return Err(Error::message(format!(
                "端口 {} 已被占用，请通过 --port 指定其他端口",
                port
            )));
        }
    };
    let (cancel_tx, cancel_rx) = watch::channel(false);
    let engine = EngineRuntime::new(data_dir, cli.reference, cli.no_device);
    let engine_task = tokio::spawn({
        let engine = engine.clone();
        let cancel_rx = cancel_rx.clone();
        async move {
            engine.start(cancel_rx).await;
        }
    });
    let (quit_tx, mut quit_rx) = watch::channel(());
    let dashboard = Dashboard::new(address, engine, quit_tx);
    let tray_stop = std::sync::Arc::new(AtomicBool::new(false));
    if !cli.no_tray {
        platform::run_tray(
            page.clone(),
            dashboard.state.quit.clone(),
            tray_stop.clone(),
        );
    }
    if open_browser {
        let _ = platform::open_browser(&page);
    }
    let mut shutdown_cancel_rx = cancel_rx.clone();
    let shutdown_cancel_tx = cancel_tx.clone();
    let shutdown = async move {
        tokio::select! {
            _ = quit_rx.changed() => {}
            _ = shutdown_cancel_rx.changed() => {}
            _ = signal::ctrl_c() => {
                let _ = shutdown_cancel_tx.send(true);
            }
        }
    };
    let result = axum::serve(listener, dashboard.router().into_make_service())
        .with_graceful_shutdown(shutdown)
        .await;
    tray_stop.store(true, Ordering::Relaxed);
    let _ = cancel_tx.send(true);
    dashboard.state.ds_test.stop().await;
    dashboard.state.engine.stop().await;
    let _ = tokio::time::timeout(Duration::from_secs(5), engine_task).await;
    result.map_err(|error| Error::message(format!("本地服务失败：{error}")))
}

fn resolve_data_dir(value: Option<&str>) -> AppResult<PathBuf> {
    let path = match value {
        Some(value) => PathBuf::from(value),
        None => std::env::var_os("LOCALAPPDATA")
            .map(|value| PathBuf::from(value).join("FLY-Haptics"))
            .ok_or_else(|| Error::message("无法确定本地应用数据目录"))?,
    };
    std::path::absolute(path).map_err(Into::into)
}

async fn is_own_instance(address: SocketAddr) -> AppResult<bool> {
    let response = tokio::time::timeout(
        Duration::from_secs(2),
        reqwest::get(format!("http://{address}/api/app")),
    )
    .await
    .map_err(|_| Error::message("端口被其他程序占用"))?
    .map_err(|_| Error::message("端口被其他程序占用"))?;
    if response.status() != StatusCode::OK {
        return Ok(false);
    }
    let value: Value = response.json().await?;
    Ok(value.get("app").and_then(Value::as_str) == Some(APP_NAME))
}
