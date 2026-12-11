use axum::http::Method;

pub const ROUTES: &[(&str, &[Method])] = &[
    ("/api/info", &[Method::GET]),
    ("/api/audio-link/state", &[Method::GET]),
    ("/api/audio-link/wave", &[Method::GET]),
    ("/api/state", &[Method::GET]),
    ("/api/native/wave", &[Method::GET]),
    ("/api/xds/wave", &[Method::GET]),
    ("/api/user/options", &[Method::GET]),
    ("/api/user/profiles", &[Method::GET]),
    ("/api/user/profile", &[Method::GET, Method::POST]),
    ("/api/user/profile/apply", &[Method::POST]),
    ("/api/mode-profile", &[Method::GET, Method::POST]),
    ("/api/motors", &[Method::POST]),
    ("/api/audio-link/device", &[Method::POST]),
    ("/api/audio-link/command", &[Method::POST]),
    ("/api/audio-link/adapter", &[Method::POST]),
    ("/api/xds/driver", &[Method::GET]),
    ("/api/xds/install", &[Method::POST]),
    ("/api/release/preferences", &[Method::GET, Method::POST]),
    ("/api/session/record/status", &[Method::GET]),
    ("/api/session/record/start", &[Method::POST]),
    ("/api/session/record/stop", &[Method::POST]),
    ("/api/telemetry/observe", &[Method::GET]),
    ("/api/release/status", &[Method::GET]),
    ("/api/game-profile", &[Method::GET]),
    ("/api/presets", &[Method::GET]),
    ("/api/presets/select", &[Method::POST]),
    ("/api/input/on", &[Method::POST]),
    ("/api/input/off", &[Method::POST]),
];

pub fn allows(path: &str, method: &Method) -> bool {
    ROUTES
        .iter()
        .find_map(|(route, methods)| (*route == path).then_some(*methods))
        .is_some_and(|methods| methods.contains(method))
}

pub fn exists(path: &str) -> bool {
    ROUTES.iter().any(|(route, _)| *route == path)
}
