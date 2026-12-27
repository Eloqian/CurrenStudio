//! The HTTP client every outgoing request starts from.

use std::net::{IpAddr, Ipv4Addr, SocketAddr};

use reqwest::Url;

pub(crate) fn is_loopback_host(host: &str) -> bool {
    host == "127.0.0.1"
        || host == "[::1]"
        || host == "::1"
        || host.eq_ignore_ascii_case("localhost")
}

/// Every request goes through the system proxy, except to this computer.
pub(crate) fn client_for(url: &Url) -> reqwest::ClientBuilder {
    let host = url.host_str().unwrap_or("");
    let mut builder = reqwest::Client::builder()
        .user_agent(concat!("CurrenStudio/", env!("CARGO_PKG_VERSION")));
    if is_loopback_host(host) {
        builder = builder.no_proxy();
        if host.eq_ignore_ascii_case("localhost") {
            let port = url.port_or_known_default().unwrap_or(80);
            builder = builder.resolve(
                host,
                SocketAddr::new(IpAddr::V4(Ipv4Addr::LOCALHOST), port),
            );
        }
    }
    builder
}
