use std::{
    collections::HashMap,
    net::SocketAddr,
    sync::{
        Arc,
        atomic::{AtomicU32, Ordering},
    },
    time::{Duration, Instant},
};

use axum::{
    Json, Router,
    extract::{
        State,
        ws::{Message, WebSocket, WebSocketUpgrade},
    },
    response::IntoResponse,
    routing::get,
};
use futures_util::{SinkExt, StreamExt};
use serde::{Deserialize, Serialize};
use tokio::{
    net::UdpSocket,
    sync::{RwLock, broadcast},
};
use tracing::{info, warn};

const PACKET_MAGIC: &[u8; 4] = b"BVMP";
const PACKET_STATE: u8 = 1;
const PACKET_SNAPSHOT: u8 = 2;
const PLAYER_TIMEOUT: Duration = Duration::from_secs(15);

#[derive(Clone, Debug, Serialize, Deserialize)]
struct PlayerState {
    id: u32,
    name: String,
    x: f32,
    y: f32,
    z: f32,
    yaw: f32,
    vx: f32,
    vy: f32,
    vz: f32,
    vehicle_model: u32,
    flags: u16,
}

struct LivePlayer {
    state: PlayerState,
    udp_addr: Option<SocketAddr>,
    last_seen: Instant,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(tag = "type", rename_all = "snake_case")]
enum WsEvent {
    Welcome {
        player_id: u32,
        server_name: String,
        udp_port: u16,
        players: Vec<PlayerState>,
    },
    PlayerJoined {
        id: u32,
        name: String,
    },
    PlayerLeft {
        id: u32,
        name: String,
    },
    Chat {
        from_id: u32,
        from: String,
        text: String,
    },
    Players {
        players: Vec<PlayerState>,
    },
}

#[derive(Deserialize)]
#[serde(tag = "type", rename_all = "snake_case")]
enum WsClientMsg {
    Join {
        name: String,
    },
    Chat {
        text: String,
    },
    State {
        x: f32,
        y: f32,
        z: f32,
        yaw: f32,
        #[serde(default)]
        vx: f32,
        #[serde(default)]
        vy: f32,
        #[serde(default)]
        vz: f32,
        #[serde(default)]
        vehicle_model: u32,
        #[serde(default)]
        flags: u16,
    },
}

#[derive(Serialize)]
struct StatusResponse {
    server_name: String,
    version: &'static str,
    udp_port: u16,
    http_port: u16,
    max_players: usize,
    online: usize,
    players: Vec<PlayerSummary>,
}

#[derive(Serialize)]
struct PlayerSummary {
    id: u32,
    name: String,
    x: f32,
    y: f32,
    z: f32,
    vehicle_model: u32,
}

struct AppState {
    server_name: String,
    udp_port: u16,
    http_port: u16,
    max_players: usize,
    next_id: AtomicU32,
    players: RwLock<HashMap<u32, LivePlayer>>,
    events: broadcast::Sender<WsEvent>,
}

/// Binary UDP packet layout (42 bytes):
/// [0..4]   magic "BVMP"
/// [4]      kind (1 = client state, 2 = server broadcast)
/// [5..9]   player_id (u32 LE)
/// [9..13]  x (f32 LE)
/// [13..17] y (f32 LE)
/// [17..21] z (f32 LE)
/// [21..25] yaw (f32 LE)
/// [25..29] vx (f32 LE)
/// [29..33] vy (f32 LE)
/// [33..37] vz (f32 LE)
/// [37..41] vehicle_model (u32 LE)
/// [41..43] flags (u16 LE) -> total 43 bytes
fn encode_state_packet(kind: u8, s: &PlayerState) -> [u8; 43] {
    let mut buf = [0u8; 43];
    buf[0..4].copy_from_slice(PACKET_MAGIC);
    buf[4] = kind;
    buf[5..9].copy_from_slice(&s.id.to_le_bytes());
    buf[9..13].copy_from_slice(&s.x.to_le_bytes());
    buf[13..17].copy_from_slice(&s.y.to_le_bytes());
    buf[17..21].copy_from_slice(&s.z.to_le_bytes());
    buf[21..25].copy_from_slice(&s.yaw.to_le_bytes());
    buf[25..29].copy_from_slice(&s.vx.to_le_bytes());
    buf[29..33].copy_from_slice(&s.vy.to_le_bytes());
    buf[33..37].copy_from_slice(&s.vz.to_le_bytes());
    buf[37..41].copy_from_slice(&s.vehicle_model.to_le_bytes());
    buf[41..43].copy_from_slice(&s.flags.to_le_bytes());
    buf
}

fn decode_state_packet(buf: &[u8]) -> Option<(u32, f32, f32, f32, f32, f32, f32, f32, u32, u16)> {
    if buf.len() < 43 || &buf[0..4] != PACKET_MAGIC || buf[4] != PACKET_STATE {
        return None;
    }
    let id = u32::from_le_bytes(buf[5..9].try_into().ok()?);
    let x = f32::from_le_bytes(buf[9..13].try_into().ok()?);
    let y = f32::from_le_bytes(buf[13..17].try_into().ok()?);
    let z = f32::from_le_bytes(buf[17..21].try_into().ok()?);
    let yaw = f32::from_le_bytes(buf[21..25].try_into().ok()?);
    let vx = f32::from_le_bytes(buf[25..29].try_into().ok()?);
    let vy = f32::from_le_bytes(buf[29..33].try_into().ok()?);
    let vz = f32::from_le_bytes(buf[33..37].try_into().ok()?);
    let vehicle_model = u32::from_le_bytes(buf[37..41].try_into().ok()?);
    let flags = u16::from_le_bytes(buf[41..43].try_into().ok()?);
    Some((id, x, y, z, yaw, vx, vy, vz, vehicle_model, flags))
}

#[tokio::main]
async fn main() {
    tracing_subscriber::fmt()
        .with_env_filter(
            tracing_subscriber::EnvFilter::try_from_default_env()
                .unwrap_or_else(|_| tracing_subscriber::EnvFilter::new("info")),
        )
        .init();

    let server_name =
        std::env::var("SERVER_NAME").unwrap_or_else(|_| "BorrieVI Freeroam".to_owned());
    let udp_port: u16 = std::env::var("PORT")
        .ok()
        .and_then(|v| v.parse().ok())
        .unwrap_or(7777);
    let http_port: u16 = std::env::var("HTTP_PORT")
        .ok()
        .and_then(|v| v.parse().ok())
        .unwrap_or(7778);
    let max_players: usize = std::env::var("MAX_PLAYERS")
        .ok()
        .and_then(|v| v.parse().ok())
        .unwrap_or(32);

    let (events_tx, _) = broadcast::channel(256);
    let state = Arc::new(AppState {
        server_name: server_name.clone(),
        udp_port,
        http_port,
        max_players,
        next_id: AtomicU32::new(1),
        players: RwLock::new(HashMap::new()),
        events: events_tx,
    });

    // 1. UDP 30 Hz state sync loop
    let udp_state = state.clone();
    tokio::spawn(async move {
        let bind_addr = format!("0.0.0.0:{udp_port}");
        let socket = match UdpSocket::bind(&bind_addr).await {
            Ok(s) => Arc::new(s),
            Err(err) => {
                warn!("Failed to bind UDP {bind_addr}: {err}");
                return;
            }
        };
        info!("UDP state sync listening on {bind_addr}");

        let mut buf = [0u8; 512];
        loop {
            let Ok((len, peer)) = socket.recv_from(&mut buf).await else {
                continue;
            };
            let Some((id, x, y, z, yaw, vx, vy, vz, vehicle_model, flags)) =
                decode_state_packet(&buf[..len])
            else {
                continue;
            };

            let (packet, peers): (Option<[u8; 43]>, Vec<SocketAddr>) = {
                let mut map = udp_state.players.write().await;
                if let Some(p) = map.get_mut(&id) {
                    p.state.x = x;
                    p.state.y = y;
                    p.state.z = z;
                    p.state.yaw = yaw;
                    p.state.vx = vx;
                    p.state.vy = vy;
                    p.state.vz = vz;
                    p.state.vehicle_model = vehicle_model;
                    p.state.flags = flags;
                    p.udp_addr = Some(peer);
                    p.last_seen = Instant::now();
                    let pkt = encode_state_packet(PACKET_SNAPSHOT, &p.state);
                    let others = map
                        .iter()
                        .filter(|&(&other_id, _)| other_id != id)
                        .filter_map(|(_, other)| other.udp_addr)
                        .collect();
                    (Some(pkt), others)
                } else {
                    (None, Vec::new())
                }
            };

            if let Some(pkt) = packet {
                for target in peers {
                    let _ = socket.send_to(&pkt, target).await;
                }
            }
        }
    });

    // 2. Periodic cleanup of timed-out players
    let sweep_state = state.clone();
    tokio::spawn(async move {
        let mut tick = tokio::time::interval(Duration::from_secs(5));
        loop {
            tick.tick().await;
            let now = Instant::now();
            let mut removed = Vec::new();
            {
                let mut map = sweep_state.players.write().await;
                map.retain(|&id, p| {
                    let alive = now.duration_since(p.last_seen) < PLAYER_TIMEOUT;
                    if !alive {
                        removed.push((id, p.state.name.clone()));
                    }
                    alive
                });
            }
            for (id, name) in removed {
                info!(id, %name, "Player timed out");
                let _ = sweep_state.events.send(WsEvent::PlayerLeft { id, name });
            }
        }
    });

    // 3. HTTP status + WebSocket lobby/chat server
    let app = Router::new()
        .route("/status", get(handle_status))
        .route("/ws", get(handle_ws))
        .with_state(state);

    let http_addr = format!("0.0.0.0:{http_port}");
    let listener = tokio::net::TcpListener::bind(&http_addr)
        .await
        .expect("Failed to bind HTTP/WebSocket port");
    info!(
        %server_name,
        udp_port,
        http_port,
        max_players,
        "BorrieVI Multiplayer Server ready! Status: http://0.0.0.0:{http_port}/status"
    );
    axum::serve(listener, app).await.expect("HTTP server error");
}

async fn handle_status(State(state): State<Arc<AppState>>) -> Json<StatusResponse> {
    let map = state.players.read().await;
    let players = map
        .values()
        .map(|p| PlayerSummary {
            id: p.state.id,
            name: p.state.name.clone(),
            x: p.state.x,
            y: p.state.y,
            z: p.state.z,
            vehicle_model: p.state.vehicle_model,
        })
        .collect::<Vec<_>>();
    Json(StatusResponse {
        server_name: state.server_name.clone(),
        version: env!("CARGO_PKG_VERSION"),
        udp_port: state.udp_port,
        http_port: state.http_port,
        max_players: state.max_players,
        online: players.len(),
        players,
    })
}

async fn handle_ws(ws: WebSocketUpgrade, State(state): State<Arc<AppState>>) -> impl IntoResponse {
    ws.on_upgrade(move |socket| ws_session(socket, state))
}

async fn ws_session(socket: WebSocket, state: Arc<AppState>) {
    let (mut sender, mut receiver) = socket.split();
    let mut rx = state.events.subscribe();
    let mut my_id: Option<u32> = None;
    let mut my_name = String::new();

    let send_task = tokio::spawn(async move {
        while let Ok(evt) = rx.recv().await {
            if let Ok(json) = serde_json::to_string(&evt) {
                if sender.send(Message::Text(json.into())).await.is_err() {
                    break;
                }
            }
        }
    });

    while let Some(Ok(msg)) = receiver.next().await {
        let Message::Text(text) = msg else {
            continue;
        };
        let Ok(parsed) = serde_json::from_str::<WsClientMsg>(&text) else {
            continue;
        };

        match parsed {
            WsClientMsg::Join { name } => {
                if my_id.is_some() {
                    continue;
                }
                let clean: String = name
                    .trim()
                    .chars()
                    .filter(|c| !c.is_control())
                    .take(24)
                    .collect();
                let clean = if clean.is_empty() {
                    "Player".to_owned()
                } else {
                    clean
                };

                let mut map = state.players.write().await;
                if map.len() >= state.max_players {
                    continue;
                }
                let id = state.next_id.fetch_add(1, Ordering::Relaxed);
                let player = PlayerState {
                    id,
                    name: clean.clone(),
                    x: 0.0,
                    y: 0.0,
                    z: 0.0,
                    yaw: 0.0,
                    vx: 0.0,
                    vy: 0.0,
                    vz: 0.0,
                    vehicle_model: 0,
                    flags: 0,
                };
                map.insert(
                    id,
                    LivePlayer {
                        state: player,
                        udp_addr: None,
                        last_seen: Instant::now(),
                    },
                );
                let snapshot: Vec<PlayerState> = map.values().map(|p| p.state.clone()).collect();
                drop(map);

                my_id = Some(id);
                my_name = clean.clone();
                info!(id, name = %clean, "Player joined");

                let _ = state.events.send(WsEvent::Welcome {
                    player_id: id,
                    server_name: state.server_name.clone(),
                    udp_port: state.udp_port,
                    players: snapshot,
                });
                let _ = state.events.send(WsEvent::PlayerJoined { id, name: clean });
            }
            WsClientMsg::Chat { text } => {
                let Some(id) = my_id else { continue };
                let clean: String = text
                    .trim()
                    .chars()
                    .filter(|c| !c.is_control())
                    .take(200)
                    .collect();
                if clean.is_empty() {
                    continue;
                }
                if let Some(p) = state.players.write().await.get_mut(&id) {
                    p.last_seen = Instant::now();
                }
                info!(id, from = %my_name, %clean, "Chat");
                let _ = state.events.send(WsEvent::Chat {
                    from_id: id,
                    from: my_name.clone(),
                    text: clean,
                });
            }
            WsClientMsg::State {
                x,
                y,
                z,
                yaw,
                vx,
                vy,
                vz,
                vehicle_model,
                flags,
            } => {
                let Some(id) = my_id else { continue };
                let mut map = state.players.write().await;
                if let Some(p) = map.get_mut(&id) {
                    p.state.x = x;
                    p.state.y = y;
                    p.state.z = z;
                    p.state.yaw = yaw;
                    p.state.vx = vx;
                    p.state.vy = vy;
                    p.state.vz = vz;
                    p.state.vehicle_model = vehicle_model;
                    p.state.flags = flags;
                    p.last_seen = Instant::now();
                }
            }
        }
    }

    send_task.abort();
    if let Some(id) = my_id {
        state.players.write().await.remove(&id);
        info!(id, name = %my_name, "Player disconnected");
        let _ = state.events.send(WsEvent::PlayerLeft { id, name: my_name });
    }
}
