//! Separated `/ws/control` (ordered state sync) and `/ws/frames` (drop-stale atomic binary JPEG stream).

use std::sync::Arc;
use std::time::Duration;

use axum::extract::ws::{Message, WebSocket, WebSocketUpgrade};
use axum::http::{StatusCode, Uri};
use axum::response::IntoResponse;
use axum::{Extension, extract::State};
use futures_util::{Sink, SinkExt, Stream, StreamExt};
use serde::Deserialize;
use serde_json::json;

use crate::ServerState;
use crate::auth::{
    ServerSecurityConfig, authenticate_token_str, has_query_token,
};
use uma_engine::EngineService;

const WS_AUTH_TIMEOUT: Duration = Duration::from_secs(5);
const WS_WRITE_TIMEOUT: Duration = Duration::from_millis(750);
const MAX_WS_FRAME_BYTES: usize = 4 * 1024 * 1024;
const MAX_WS_INBOUND_BYTES: usize = 64 * 1024;

#[derive(Debug, Deserialize)]
struct FirstFrameAuth {
    #[serde(rename = "type")]
    msg_type: String,
    token: String,
}

#[derive(Debug, Deserialize)]
#[serde(tag = "type", rename_all = "snake_case")]
enum ControlCommand {
    Ping,
    Sync,
}

#[derive(Clone, Copy)]
enum Channel {
    Control,
    Frames,
}

pub(crate) async fn ws_control_handler(
    State(state): State<Arc<ServerState>>,
    Extension(config): Extension<Arc<ServerSecurityConfig>>,
    uri: Uri,
    ws: WebSocketUpgrade,
) -> Result<impl IntoResponse, StatusCode> {
    upgrade(ws, uri, state, config, Channel::Control)
}

pub(crate) async fn ws_frames_handler(
    State(state): State<Arc<ServerState>>,
    Extension(config): Extension<Arc<ServerSecurityConfig>>,
    uri: Uri,
    ws: WebSocketUpgrade,
) -> Result<impl IntoResponse, StatusCode> {
    upgrade(ws, uri, state, config, Channel::Frames)
}

fn upgrade(
    ws: WebSocketUpgrade,
    uri: Uri,
    state: Arc<ServerState>,
    config: Arc<ServerSecurityConfig>,
    channel: Channel,
) -> Result<impl IntoResponse, StatusCode> {
    if has_query_token(&uri) {
        return Err(StatusCode::UNAUTHORIZED);
    }
    Ok(ws
        .max_message_size(MAX_WS_INBOUND_BYTES)
        .max_frame_size(MAX_WS_INBOUND_BYTES)
        .on_upgrade(move |mut socket| async move {
            if authenticate_first_frame(&mut socket, &config).await {
                let _ = session(socket, &state.engine, channel).await;
            }
        }))
}

fn text(value: serde_json::Value) -> Message {
    Message::Text(value.to_string().into())
}

async fn authenticate_first_frame(
    socket: &mut WebSocket,
    security: &ServerSecurityConfig,
) -> bool {
    let (code, detail) = match tokio::time::timeout(WS_AUTH_TIMEOUT, socket.recv()).await {
        Err(_) => ("auth_timeout", "No authentication frame within five seconds"),
        Ok(Some(Ok(Message::Text(text)))) => match serde_json::from_str::<FirstFrameAuth>(&text) {
            Err(_) => ("malformed_auth", "Malformed authentication frame"),
            Ok(frame) if frame.msg_type != "auth" => ("auth_required", "Expected authentication frame"),
            Ok(frame) if authenticate_token_str(&frame.token, security) => return true,
            Ok(_) => ("unauthorized", "Invalid token"),
        },
        _ => ("auth_required", "Expected text authentication frame"),
    };
    let _ = send(socket, text(json!({"type":"auth_error", "code":code, "detail":detail}))).await;
    false
}

async fn send(sender: &mut (impl Sink<Message> + Unpin), message: Message) -> Result<(), ()> {
    tokio::time::timeout(WS_WRITE_TIMEOUT, sender.send(message))
        .await
        .map_err(|_| ())?
        .map_err(|_| ())
}

async fn session(
    mut socket: WebSocket,
    engine: &EngineService,
    channel: Channel,
) -> Result<(), ()> {
    let ok = text(json!({"type":"auth_ok","role":"control"}));
    match channel {
        Channel::Control => {
            send(&mut socket, ok).await?;
            let (sender, receiver) = socket.split();
            control_loop(sender, receiver, engine).await
        }
        Channel::Frames => {
            let broadcaster = engine.frame_broadcaster();
            // The latch has no source_epoch. Even the same instance_id and
            // viewport_ver can recur after reconnect. Subscribe before auth_ok
            // and only deliver publications newer than this subscription.
            let mut frames = broadcaster.subscribe();
            send(&mut socket, ok).await?;
            let mut last = None;
            loop {
                tokio::select! {
                    changed = frames.changed() => {
                        changed.map_err(|_| ())?;
                        let latest = frames.borrow_and_update().clone();
                        let Some(frame) = latest else { continue };
                        let seq = frame.header.publish_seq;
                        if let Some(prev) = last {
                            broadcaster.record_dropped(seq.saturating_sub(prev + 1));
                        }
                        last = Some(seq);
                        if frame.ws_payload.len() <= MAX_WS_FRAME_BYTES {
                            send(&mut socket, Message::Binary(frame.ws_payload.clone())).await?;
                        }
                    }
                    incoming = socket.recv() => {
                        if matches!(incoming, Some(Ok(Message::Close(_))) | None | Some(Err(_))) {
                            return Ok(());
                        }
                    }
                }
            }
        }
    }
}

async fn control_loop(
    mut sender: impl Sink<Message> + Unpin,
    mut receiver: impl Stream<Item = Result<Message, axum::Error>> + Unpin,
    engine: &EngineService,
) -> Result<(), ()> {
    let mut changes = engine.subscribe_state_changes();
    let snapshot = || text(json!({"type":"snapshot","data": engine.snapshot()}));
    send(&mut sender, snapshot()).await?;
    loop {
        let reply = tokio::select! {
            changed = changes.changed() => {
                changed.map_err(|_| ())?;
                snapshot()
            }
            incoming = receiver.next() => {
                let raw = match incoming {
                    Some(Ok(Message::Text(raw))) => raw,
                    Some(Ok(Message::Close(_))) | None | Some(Err(_)) => return Ok(()),
                    _ => continue,
                };
                match serde_json::from_str::<ControlCommand>(&raw) {
                    Ok(ControlCommand::Ping) => text(json!({"type":"pong"})),
                    Ok(ControlCommand::Sync) => snapshot(),
                    Err(_) => continue,
                }
            }
        };
        send(&mut sender, reply).await?;
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use futures_util::{sink, stream};
    use std::future::ready;

    #[tokio::test]
    async fn failed_reply_terminates_before_the_next_command() {
        let engine = EngineService::new(uma_core::AppConfig::default());
        let mut writes = 0;
        let sink = sink::unfold((), |(), _| {
            writes += 1;
            ready(if writes == 1 { Ok(()) } else { Err(()) })
        });
        let mut commands = stream::iter([
            Ok(text(json!({"type":"ping"}))),
            Ok(text(json!({"type":"sync"}))),
        ]);
        assert!(
            control_loop(sink, &mut commands, &engine)
                .await
                .is_err()
        );
        assert_eq!(writes, 2);
        assert!(commands.next().await.is_some());
    }
}
