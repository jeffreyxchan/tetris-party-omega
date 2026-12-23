mod bot;
mod room;
mod rules;
mod tetris;

use std::net::SocketAddr;
use std::path::PathBuf;
use std::sync::Arc;

use axum::extract::ws::{Message, WebSocket};
use axum::extract::{Path, Query, State, WebSocketUpgrade};
use axum::http::StatusCode;
use axum::response::{Html, IntoResponse, Json};
use axum::routing::{get, post};
use axum::Router;
use serde::{Deserialize, Serialize};
use tokio::sync::mpsc;
use tower_http::cors::CorsLayer;
use tower_http::services::ServeDir;
use tracing::{info, warn};
use uuid::Uuid;

use crate::room::{ClientMsg, RoomCommand, RoomRegistry, ServerMsg};

#[derive(Clone)]
struct AppState {
    registry: Arc<RoomRegistry>,
    static_dir: PathBuf,
}

#[derive(Serialize)]
struct CreateRoomResponse {
    code: String,
    tv_url: String,
    play_url: String,
}

#[derive(Deserialize)]
struct WsQuery {
    role: Option<String>,
    code: Option<String>,
    name: Option<String>,
    token: Option<String>,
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

    let state = AppState {
        registry: RoomRegistry::new(),
        static_dir: static_dir.clone(),
    };

    let app = Router::new()
        .route("/api/health", get(health_handler))
        .route("/api/rooms", post(create_room_handler))
        .route("/api/rooms/{code}", get(room_exists_handler))
        .route("/ws", get(ws_handler))
        .route("/", get(index_page))
        .route("/tv", get(tv_page))
        .route("/tv/{code}", get(tv_page_with_code))
        .route("/play", get(play_page))
        .route("/play/{code}", get(play_page_with_code))
        .nest_service("/static", ServeDir::new(&static_dir))
        .fallback_service(ServeDir::new(&static_dir))
        .layer(CorsLayer::permissive())
        .with_state(state);

    let addr = SocketAddr::from(([0, 0, 0, 0], port));
    info!("Tetris Party Omega listening on http://{addr}");
    let listener = tokio::net::TcpListener::bind(addr).await.unwrap();
    axum::serve(listener, app).await.unwrap();
}

async fn health_handler() -> Json<serde_json::Value> {
    Json(serde_json::json!({ "ok": true, "service": "tetris-party-omega" }))
}

async fn create_room_handler(State(state): State<AppState>) -> Json<CreateRoomResponse> {
    let handle = state.registry.create_room();
    Json(CreateRoomResponse {
        tv_url: format!("/tv/{}", handle.code),
        play_url: format!("/play/{}", handle.code),
        code: handle.code,
    })
}

async fn room_exists_handler(
    State(state): State<AppState>,
    Path(code): Path<String>,
) -> impl IntoResponse {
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

async fn handle_socket(mut socket: WebSocket, query: WsQuery, state: AppState) {
    let role = query.role.unwrap_or_else(|| "player".to_string());
    let is_tv = role == "tv";

    let room_handle = if is_tv {
        if let Some(code) = query.code.as_deref().filter(|c| !c.trim().is_empty()) {
            match state.registry.get_room(code) {
                Some(r) => r,
                None => state.registry.create_room(),
            }
        } else {
            state.registry.create_room()
        }
    } else {
        let Some(code) = query.code.as_deref().filter(|c| !c.trim().is_empty()) else {
            let err = serde_json::to_string(&ServerMsg::Error {
                message: "Room code is required.".to_string(),
            })
            .unwrap();
            let _ = socket.send(Message::Text(err.into())).await;
            return;
        };
        match state.registry.get_room(code) {
            Some(r) => r,
            None => {
                let err = serde_json::to_string(&ServerMsg::Error {
                    message: format!("Room '{}' not found.", code.to_uppercase()),
                })
                .unwrap();
                let _ = socket.send(Message::Text(err.into())).await;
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
