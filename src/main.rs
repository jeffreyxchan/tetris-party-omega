mod bot;
mod room;
mod rules;
mod tetris;

use std::net::SocketAddr;
use std::path::PathBuf;
use std::sync::Arc;
use std::time::{Duration, SystemTime, UNIX_EPOCH};

use axum::extract::ws::{Message, WebSocket};
use axum::extract::{Path, Query, State, WebSocketUpgrade};
use axum::http::header::CONTENT_TYPE;
use axum::http::{HeaderMap, HeaderName, HeaderValue, Method, StatusCode};
use axum::response::{Html, IntoResponse, Json};
use axum::routing::get;
use axum::Router;
use rand::Rng;
use serde::{Deserialize, Serialize};
use tokio::sync::mpsc;
use tower_http::cors::CorsLayer;
use tower_http::services::ServeDir;
use tracing::{info, warn};
use uuid::Uuid;

use crate::room::{ClientMsg, RoomCommand, RoomLimits, RoomRegistry, RoomSummary, ServerMsg};

/// Default event cutoff: Jan 31, 2027 23:59:59 PST (UTC-8)
const DEFAULT_ACTIVE_UNTIL: &str = "2027-02-01T07:59:59Z";
const DEFAULT_MAX_ROOMS: usize = 10;
const DEFAULT_ROOM_IDLE_EMPTY_SECS: u64 = 600;
const DEFAULT_ROOM_MAX_LIFETIME_SECS: u64 = 14_400;

const DEFAULT_ALLOWED_ORIGINS: &[&str] = &[
    "https://jeffreyxchan.github.io",
    "https://tetris-party-omega-1029215148482.us-west1.run.app",
    "http://localhost:8080",
    "http://127.0.0.1:8080",
];

#[derive(Clone)]
struct AppState {
    registry: Arc<RoomRegistry>,
    static_dir: PathBuf,
    host_password: Arc<String>,
    host_password_from_env: bool,
    active_until_epoch: Option<u64>,
    active_until_label: Option<String>,
}

impl AppState {
    fn is_service_active(&self) -> bool {
        match self.active_until_epoch {
            None => true,
            Some(cutoff) => now_epoch_secs() <= cutoff,
        }
    }

    fn verify_host_password(&self, candidate: &str) -> bool {
        constant_time_eq(candidate.as_bytes(), self.host_password.as_bytes())
    }

    fn verify_host_headers(&self, headers: &HeaderMap) -> bool {
        headers
            .get("x-host-password")
            .and_then(|v| v.to_str().ok())
            .is_some_and(|pw| self.verify_host_password(pw))
    }

    fn expired_message(&self) -> String {
        match &self.active_until_label {
            Some(label) => format!("This event has ended (active through {label})."),
            None => "This event has ended.".to_string(),
        }
    }
}

#[derive(Serialize)]
struct CreateRoomResponse {
    code: String,
    tv_token: String,
    tv_url: String,
    play_url: String,
}

#[derive(Serialize)]
struct ListRoomsResponse {
    count: usize,
    max_rooms: usize,
    rooms: Vec<RoomSummary>,
}

#[derive(Serialize)]
struct ClearRoomsResponse {
    cleared: usize,
}

#[derive(Deserialize)]
struct WsQuery {
    role: Option<String>,
    code: Option<String>,
    name: Option<String>,
    token: Option<String>,
    tv_token: Option<String>,
    host_password: Option<String>,
}

#[tokio::main]
async fn main() {
    tracing_subscriber::fmt()
        .with_env_filter(
            tracing_subscriber::EnvFilter::try_from_default_env()
                .unwrap_or_else(|_| "tetris_party_omega=info,tower_http=info".into()),
        )
        .init();

    let static_dir = std::env::var("STATIC_DIR")
        .map(PathBuf::from)
        .unwrap_or_else(|_| PathBuf::from("frontend"));
    let port: u16 = std::env::var("PORT")
        .ok()
        .and_then(|v| v.parse().ok())
        .unwrap_or(8080);

    let (host_password, host_password_from_env) = match std::env::var("HOST_PASSWORD")
        .ok()
        .map(|s| s.trim().to_string())
        .filter(|s| !s.is_empty())
    {
        Some(pw) => {
            info!("Host password loaded from HOST_PASSWORD environment variable.");
            (pw, true)
        }
        None => {
            let generated = generate_ephemeral_password(12);
            warn!(
                "HOST_PASSWORD env var is not set! Generated ephemeral host password for this run: {generated}"
            );
            warn!("Set HOST_PASSWORD in Cloud Run env vars to choose your own fixed password.");
            (generated, false)
        }
    };

    let (active_until_epoch, active_until_label) = load_active_until();
    match (&active_until_epoch, &active_until_label) {
        (Some(ts), Some(label)) => info!("Event window active until {label} (epoch {ts})."),
        _ => info!("Event window cutoff disabled (ACTIVE_UNTIL=none)."),
    }

    let limits = RoomLimits {
        max_rooms: parse_env_usize("MAX_ROOMS", DEFAULT_MAX_ROOMS).max(1),
        idle_empty_timeout: Duration::from_secs(parse_env_u64(
            "ROOM_IDLE_EMPTY_SECS",
            DEFAULT_ROOM_IDLE_EMPTY_SECS,
        )),
        max_lifetime: Duration::from_secs(parse_env_u64(
            "ROOM_MAX_LIFETIME_SECS",
            DEFAULT_ROOM_MAX_LIFETIME_SECS,
        )),
    };
    info!(
        "Room limits: max_rooms={}, idle_empty_secs={}, max_lifetime_secs={}",
        limits.max_rooms,
        limits.idle_empty_timeout.as_secs(),
        limits.max_lifetime.as_secs()
    );

    let state = AppState {
        registry: RoomRegistry::new(limits),
        static_dir: static_dir.clone(),
        host_password: Arc::new(host_password),
        host_password_from_env,
        active_until_epoch,
        active_until_label,
    };

    let cors = build_cors_layer();

    let app = Router::new()
        .route("/api/health", get(health_handler))
        .route(
            "/api/rooms",
            get(list_rooms_handler)
                .post(create_room_handler)
                .delete(clear_rooms_handler),
        )
        .route(
            "/api/rooms/{code}",
            get(room_exists_handler).delete(delete_room_handler),
        )
        .route("/ws", get(ws_handler))
        .route("/", get(index_page))
        .route("/tv", get(tv_page))
        .route("/tv/{code}", get(tv_page_with_code))
        .route("/play", get(play_page))
        .route("/play/{code}", get(play_page_with_code))
        .nest_service("/static", ServeDir::new(&static_dir))
        .fallback_service(ServeDir::new(&static_dir))
        .layer(cors)
        .with_state(state);

    let addr = SocketAddr::from(([0, 0, 0, 0], port));
    info!("Tetris Party Omega listening on http://{addr}");
    let listener = tokio::net::TcpListener::bind(addr).await.unwrap();
    axum::serve(listener, app).await.unwrap();
}

fn build_cors_layer() -> CorsLayer {
    let mut origins: Vec<HeaderValue> = DEFAULT_ALLOWED_ORIGINS
        .iter()
        .filter_map(|o| HeaderValue::from_str(o).ok())
        .collect();

    if let Ok(extra) = std::env::var("ALLOWED_ORIGINS") {
        for raw in extra.split(',') {
            let trimmed = raw.trim();
            if !trimmed.is_empty() {
                if let Ok(val) = HeaderValue::from_str(trimmed) {
                    if !origins.contains(&val) {
                        origins.push(val);
                    }
                }
            }
        }
    }

    CorsLayer::new()
        .allow_origin(origins)
        .allow_methods([Method::GET, Method::POST, Method::DELETE, Method::OPTIONS])
        .allow_headers([CONTENT_TYPE, HeaderName::from_static("x-host-password")])
}

fn parse_env_usize(name: &str, default: usize) -> usize {
    std::env::var(name)
        .ok()
        .and_then(|v| v.trim().parse().ok())
        .unwrap_or(default)
}

fn parse_env_u64(name: &str, default: u64) -> u64 {
    std::env::var(name)
        .ok()
        .and_then(|v| v.trim().parse().ok())
        .unwrap_or(default)
}

fn generate_ephemeral_password(len: usize) -> String {
    const CHARS: &[u8] = b"abcdefghjkmnpqrstuvwxyzABCDEFGHJKMNPQRSTUVWXYZ23456789";
    let mut rng = rand::thread_rng();
    (0..len)
        .map(|_| CHARS[rng.gen_range(0..CHARS.len())] as char)
        .collect()
}

fn constant_time_eq(a: &[u8], b: &[u8]) -> bool {
    if a.len() != b.len() {
        return false;
    }
    let mut diff = 0u8;
    for (x, y) in a.iter().zip(b.iter()) {
        diff |= x ^ y;
    }
    diff == 0
}

fn now_epoch_secs() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap_or_default()
        .as_secs()
}

fn load_active_until() -> (Option<u64>, Option<String>) {
    let raw = std::env::var("ACTIVE_UNTIL")
        .ok()
        .map(|s| s.trim().to_string())
        .filter(|s| !s.is_empty())
        .unwrap_or_else(|| DEFAULT_ACTIVE_UNTIL.to_string());

    if raw.eq_ignore_ascii_case("none") || raw.eq_ignore_ascii_case("off") {
        return (None, None);
    }

    if let Some(ts) = parse_utc_timestamp(&raw) {
        (Some(ts), Some(raw))
    } else {
        warn!(
            "Invalid ACTIVE_UNTIL value '{raw}'; falling back to default ({DEFAULT_ACTIVE_UNTIL})."
        );
        let fallback = parse_utc_timestamp(DEFAULT_ACTIVE_UNTIL);
        (fallback, Some(DEFAULT_ACTIVE_UNTIL.to_string()))
    }
}

/// Parses Unix epoch seconds, `YYYY-MM-DD`, or `YYYY-MM-DDTHH:MM:SSZ` into UTC epoch seconds.
fn parse_utc_timestamp(input: &str) -> Option<u64> {
    let s = input.trim();
    if let Ok(epoch) = s.parse::<u64>() {
        return Some(epoch);
    }

    let (date_part, time_part) = if let Some((d, t)) = s.split_once('T') {
        (d, Some(t.strip_suffix('Z').unwrap_or(t)))
    } else {
        (s, None)
    };

    let mut d_parts = date_part.split('-');
    let year: i64 = d_parts.next()?.parse().ok()?;
    let month: u32 = d_parts.next()?.parse().ok()?;
    let day: u32 = d_parts.next()?.parse().ok()?;
    if d_parts.next().is_some() || !(1..=12).contains(&month) || !(1..=31).contains(&day) {
        return None;
    }

    let (hour, min, sec) = if let Some(tp) = time_part {
        let mut t_parts = tp.split(':');
        let h: u64 = t_parts.next()?.parse().ok()?;
        let m: u64 = t_parts.next()?.parse().ok()?;
        let sec: u64 = t_parts.next()?.parse().ok()?;
        if t_parts.next().is_some() || h > 23 || m > 59 || sec > 59 {
            return None;
        }
        (h, m, sec)
    } else {
        (23, 59, 59)
    };

    let days = days_from_civil(year, month, day);
    if days < 0 {
        return None;
    }
    Some((days as u64) * 86_400 + hour * 3600 + min * 60 + sec)
}

fn days_from_civil(year: i64, month: u32, day: u32) -> i64 {
    let y = year - if month <= 2 { 1 } else { 0 };
    let era = if y >= 0 { y } else { y - 399 } / 400;
    let yoe = (y - era * 400) as u64;
    let m = month as u64;
    let d = day as u64;
    let doy = (153 * (if m > 2 { m - 3 } else { m + 9 }) + 2) / 5 + d - 1;
    let doe = yoe * 365 + yoe / 4 - yoe / 100 + doy;
    era * 146_097 + (doe as i64) - 719_468
}

fn unauthorized_response() -> (StatusCode, Json<serde_json::Value>) {
    (
        StatusCode::UNAUTHORIZED,
        Json(serde_json::json!({ "error": "Invalid or missing host password." })),
    )
}

async fn health_handler(State(state): State<AppState>) -> Json<serde_json::Value> {
    let active = state.is_service_active();
    Json(serde_json::json!({
        "ok": true,
        "service": "tetris-party-omega",
        "active": active,
        "active_until": state.active_until_label,
        "max_rooms": state.registry.max_rooms(),
        "host_password_configured": state.host_password_from_env,
        "message": if active { serde_json::Value::Null } else { serde_json::Value::String(state.expired_message()) },
    }))
}

async fn list_rooms_handler(
    State(state): State<AppState>,
    headers: HeaderMap,
) -> impl IntoResponse {
    if !state.verify_host_headers(&headers) {
        return unauthorized_response().into_response();
    }
    let rooms = state.registry.list_rooms();
    let count = rooms.len();
    (
        StatusCode::OK,
        Json(ListRoomsResponse {
            count,
            max_rooms: state.registry.max_rooms(),
            rooms,
        }),
    )
        .into_response()
}

async fn create_room_handler(
    State(state): State<AppState>,
    headers: HeaderMap,
) -> impl IntoResponse {
    if !state.verify_host_headers(&headers) {
        return unauthorized_response().into_response();
    }
    if !state.is_service_active() {
        return (
            StatusCode::FORBIDDEN,
            Json(serde_json::json!({ "error": state.expired_message() })),
        )
            .into_response();
    }
    match state.registry.create_room() {
        Ok(handle) => (
            StatusCode::OK,
            Json(CreateRoomResponse {
                tv_url: format!("/tv/{}", handle.code),
                play_url: format!("/play/{}", handle.code),
                tv_token: handle.tv_token,
                code: handle.code,
            }),
        )
            .into_response(),
        Err(message) => (
            StatusCode::TOO_MANY_REQUESTS,
            Json(serde_json::json!({ "error": message })),
        )
            .into_response(),
    }
}

async fn clear_rooms_handler(
    State(state): State<AppState>,
    headers: HeaderMap,
) -> impl IntoResponse {
    if !state.verify_host_headers(&headers) {
        return unauthorized_response().into_response();
    }
    let cleared = state.registry.clear_all_rooms();
    info!("Cleared {cleared} open room(s)");
    (StatusCode::OK, Json(ClearRoomsResponse { cleared })).into_response()
}

async fn delete_room_handler(
    State(state): State<AppState>,
    headers: HeaderMap,
    Path(code): Path<String>,
) -> impl IntoResponse {
    if !state.verify_host_headers(&headers) {
        return unauthorized_response().into_response();
    }
    let upper = code.to_uppercase();
    if state.registry.close_room(&upper) {
        info!("Closed room {upper}");
        (
            StatusCode::OK,
            Json(serde_json::json!({ "deleted": true, "code": upper })),
        )
            .into_response()
    } else {
        (
            StatusCode::NOT_FOUND,
            Json(serde_json::json!({ "deleted": false })),
        )
            .into_response()
    }
}

async fn room_exists_handler(
    State(state): State<AppState>,
    Path(code): Path<String>,
) -> impl IntoResponse {
    if !state.is_service_active() {
        return (
            StatusCode::FORBIDDEN,
            Json(serde_json::json!({ "exists": false, "error": state.expired_message() })),
        );
    }
    if let Some(handle) = state.registry.get_room(&code) {
        (
            StatusCode::OK,
            Json(serde_json::json!({ "exists": true, "code": handle.code })),
        )
    } else {
        (
            StatusCode::NOT_FOUND,
            Json(serde_json::json!({ "exists": false })),
        )
    }
}

async fn serve_html(path: PathBuf) -> impl IntoResponse {
    match tokio::fs::read_to_string(&path).await {
        Ok(html) => (StatusCode::OK, Html(html)).into_response(),
        Err(_) => (StatusCode::NOT_FOUND, "Page not found").into_response(),
    }
}

async fn index_page(State(state): State<AppState>) -> impl IntoResponse {
    serve_html(state.static_dir.join("index.html")).await
}

async fn tv_page(State(state): State<AppState>) -> impl IntoResponse {
    serve_html(state.static_dir.join("tv.html")).await
}

async fn tv_page_with_code(
    State(state): State<AppState>,
    Path(_code): Path<String>,
) -> impl IntoResponse {
    serve_html(state.static_dir.join("tv.html")).await
}

async fn play_page(State(state): State<AppState>) -> impl IntoResponse {
    serve_html(state.static_dir.join("play.html")).await
}

async fn play_page_with_code(
    State(state): State<AppState>,
    Path(_code): Path<String>,
) -> impl IntoResponse {
    serve_html(state.static_dir.join("play.html")).await
}

async fn ws_handler(
    ws: WebSocketUpgrade,
    Query(query): Query<WsQuery>,
    State(state): State<AppState>,
) -> impl IntoResponse {
    ws.on_upgrade(move |socket| handle_socket(socket, query, state))
}

async fn send_and_close(socket: &mut WebSocket, msg: ServerMsg) {
    if let Ok(json) = serde_json::to_string(&msg) {
        let _ = socket.send(Message::Text(json.into())).await;
    }
    let _ = socket.send(Message::Close(None)).await;
}

async fn handle_socket(mut socket: WebSocket, query: WsQuery, state: AppState) {
    if !state.is_service_active() {
        send_and_close(
            &mut socket,
            ServerMsg::RoomClosed {
                message: state.expired_message(),
            },
        )
        .await;
        return;
    }

    let role = query.role.unwrap_or_else(|| "player".to_string());
    let is_tv = role == "tv";

    let room_handle = if is_tv {
        let Some(code) = query.code.as_deref().filter(|c| !c.trim().is_empty()) else {
            send_and_close(
                &mut socket,
                ServerMsg::RoomClosed {
                    message: "Create a lobby from the home page with the host password first."
                        .to_string(),
                },
            )
            .await;
            return;
        };

        let Some(handle) = state.registry.get_room(code) else {
            send_and_close(
                &mut socket,
                ServerMsg::RoomClosed {
                    message: format!("Lobby '{}' was closed or not found.", code.to_uppercase()),
                },
            )
            .await;
            return;
        };

        let token_ok = query
            .tv_token
            .as_deref()
            .is_some_and(|tok| constant_time_eq(tok.as_bytes(), handle.tv_token.as_bytes()));
        let password_ok = query
            .host_password
            .as_deref()
            .is_some_and(|pw| state.verify_host_password(pw));

        if !token_ok && !password_ok {
            send_and_close(
                &mut socket,
                ServerMsg::Error {
                    message: "Host password required to control this TV lobby.".to_string(),
                },
            )
            .await;
            return;
        }

        handle
    } else {
        let Some(code) = query.code.as_deref().filter(|c| !c.trim().is_empty()) else {
            send_and_close(
                &mut socket,
                ServerMsg::Error {
                    message: "Room code is required.".to_string(),
                },
            )
            .await;
            return;
        };
        match state.registry.get_room(code) {
            Some(r) => r,
            None => {
                send_and_close(
                    &mut socket,
                    ServerMsg::Error {
                        message: format!("Room '{}' not found.", code.to_uppercase()),
                    },
                )
                .await;
                return;
            }
        }
    };

    let (tx, mut rx) = mpsc::unbounded_channel::<ServerMsg>();
    let conn_id = Uuid::new_v4().to_string();
    let mut assigned_player_id: Option<String> = None;

    if is_tv {
        let _ = room_handle.cmd_tx.send(RoomCommand::AttachTv {
            conn_id: conn_id.clone(),
            tx,
        });
    } else {
        let _ = room_handle.cmd_tx.send(RoomCommand::JoinPlayer {
            conn_id: conn_id.clone(),
            name: query.name.unwrap_or_default(),
            token: query.token,
            tx,
        });
    }

    let mut last_seen = std::time::Instant::now();
    let mut ping_interval = tokio::time::interval_at(
        tokio::time::Instant::now() + std::time::Duration::from_secs(10),
        std::time::Duration::from_secs(10),
    );

    loop {
        tokio::select! {
            out_msg = rx.recv() => {
                let Some(out_msg) = out_msg else {
                    let _ = socket.send(Message::Close(None)).await;
                    break;
                };
                if let ServerMsg::RoomJoined { ref player_id, .. } = out_msg {
                    assigned_player_id = player_id.clone();
                }
                match serde_json::to_string(&out_msg) {
                    Ok(json) => {
                        if socket.send(Message::Text(json.into())).await.is_err() {
                            break;
                        }
                    }
                    Err(e) => warn!("Failed to serialize message: {e}"),
                }
            }
            _ = ping_interval.tick() => {
                if last_seen.elapsed() >= std::time::Duration::from_secs(25) {
                    warn!("Closing stale WebSocket connection conn_id={conn_id}");
                    let _ = socket.send(Message::Close(None)).await;
                    break;
                }
                if socket.send(Message::Ping(Vec::new().into())).await.is_err() {
                    break;
                }
            }
            incoming = socket.recv() => {
                match incoming {
                    Some(Ok(Message::Text(text))) => {
                        last_seen = std::time::Instant::now();
                        match serde_json::from_str::<ClientMsg>(&text) {
                            Ok(client_msg) => {
                                let _ = room_handle.cmd_tx.send(RoomCommand::ClientAction {
                                    player_id: assigned_player_id.clone(),
                                    is_tv,
                                    msg: client_msg,
                                });
                            }
                            Err(e) => {
                                warn!("Invalid client JSON: {e}");
                            }
                        }
                    }
                    Some(Ok(Message::Close(_))) | None => break,
                    Some(Ok(_)) => {
                        last_seen = std::time::Instant::now();
                    }
                    Some(Err(_)) => break,
                }
            }
        }
    }

    if is_tv {
        let _ = room_handle.cmd_tx.send(RoomCommand::DetachTv { conn_id });
    } else if let Some(pid) = assigned_player_id {
        let _ = room_handle.cmd_tx.send(RoomCommand::DetachPlayer {
            player_id: pid,
            conn_id,
        });
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_parse_utc_timestamp() {
        assert_eq!(parse_utc_timestamp("1970-01-01T00:00:00Z"), Some(0));
        assert_eq!(
            parse_utc_timestamp("2027-02-01T07:59:59Z"),
            Some(1_801_468_799)
        );
        assert_eq!(parse_utc_timestamp("1801468799"), Some(1_801_468_799));
        assert_eq!(
            parse_utc_timestamp("2027-01-31"),
            parse_utc_timestamp("2027-01-31T23:59:59Z")
        );
        assert_eq!(parse_utc_timestamp("not-a-date"), None);
    }

    #[test]
    fn test_constant_time_eq() {
        assert!(constant_time_eq(b"secret123", b"secret123"));
        assert!(!constant_time_eq(b"secret123", b"secret124"));
        assert!(!constant_time_eq(b"secret", b"secret123"));
    }
}
