pub mod handlers;
pub mod proxy;
pub mod routes;

use crate::bridge::BridgeRuntime;
use crate::ds_test::DsTestSession;
use crate::fusion::EngineRuntime;
use crate::presets::PresetStore;
use axum::Router;
use std::net::SocketAddr;
use tokio::sync::watch;

#[derive(Clone)]
pub struct ServerState {
    pub expected_host: String,
    pub engine: EngineRuntime,
    pub ds_test: DsTestSession,
    pub presets: PresetStore,
    pub bridge: BridgeRuntime,
    pub quit: watch::Sender<()>,
}

pub struct Dashboard {
    pub address: SocketAddr,
    pub state: ServerState,
}

impl Dashboard {
    pub fn new(address: SocketAddr, engine: EngineRuntime, quit: watch::Sender<()>) -> Self {
        let ds_test = DsTestSession::new(engine.clone());
        let presets = PresetStore::new(engine.dir().join("presets.json"));
        let bridge = BridgeRuntime::new(engine.clone());
        Self {
            address,
            state: ServerState {
                expected_host: address.to_string(),
                engine,
                ds_test,
                presets,
                bridge,
                quit,
            },
        }
    }

    pub fn router(&self) -> Router {
        Router::new()
            .fallback(handlers::dispatch)
            .with_state(self.state.clone())
    }
}
