//! The control server accepts loopback listeners only.
use std::{io, net::SocketAddr, sync::Arc};
use axum::Router;
use tokio::net::TcpListener;
use uma_engine::EngineService;
use crate::{ServerSecurityConfig, build_router_with_security};

pub async fn serve(listener: TcpListener, engine: Arc<EngineService>) -> io::Result<()> {
    serve_with_security(listener, engine, Arc::new(ServerSecurityConfig::local_random())).await
}

pub async fn serve_with_security(listener: TcpListener, engine: Arc<EngineService>, security: Arc<ServerSecurityConfig>) -> io::Result<()> {
    serve_loopback(listener, build_router_with_security(engine, security)).await
}

pub async fn serve_loopback(listener: TcpListener, app: Router) -> io::Result<()> {
    validate_listener_addr(listener.local_addr()?)?;
    axum::serve(listener, app).await
}

pub fn validate_listener_addr(addr: SocketAddr) -> io::Result<()> {
    if addr.ip().is_loopback() { return Ok(()); }
    Err(io::Error::new(io::ErrorKind::PermissionDenied, "control server requires a loopback address"))
}
