use super::*;
use http_body_util::BodyExt;
use serde_json::json;
use tower::ServiceExt;

struct MockAssets(HashMap<String, Vec<u8>>);

impl Assets<Wry> for MockAssets {
    fn get(&self, key: &AssetKey) -> Option<Cow<'_, [u8]>> {
        self.0
            .get(key.as_ref())
            .map(|v| Cow::Borrowed(v.as_slice()))
    }

    fn iter(&self) -> Box<AssetsIter<'_>> {
        Box::new(
            self.0
                .iter()
                .map(|(k, v)| (Cow::Borrowed(k.as_str()), Cow::Borrowed(v.as_slice()))),
        )
    }

    fn csp_hashes(&self, _html_path: &AssetKey) -> Box<dyn Iterator<Item = CspHash<'_>> + '_> {
        Box::new(std::iter::empty())
    }
}

fn mock_assets() -> Arc<dyn Assets<Wry>> {
    let mut map = HashMap::new();
    map.insert(
        "/index.html".to_string(),
        b"<html><body>Curren Studio</body></html>".to_vec(),
    );
    map.insert(
        "/assets/app.js".to_string(),
        b"console.log('curren-studio');".to_vec(),
    );
    Arc::new(MockAssets(map))
}

#[test]
fn bootstrap_gate_issues_single_use_and_rejects_expired_codes() {
    let gate = WebBootstrapGate::new(|| json!({ "control_token": "tok-123" }));
    let c1 = gate.issue_launch_code();
    let c2 = gate.issue_launch_code();
    assert_eq!(c1.len(), 48);
    assert_ne!(c1, c2);

    assert!(gate.exchange("wrong-code").is_none());
    let first = gate.exchange(&c1).expect("first exchange must succeed");
    assert_eq!(first["control_token"], "tok-123");
    assert!(gate.exchange(&c1).is_none(), "replay must be rejected");

    gate.insert_code_with_ttl("expired-code".to_string(), Duration::ZERO);
    assert!(gate.exchange("expired-code").is_none());
}

#[tokio::test]
async fn web_shell_router_serves_assets_and_enforces_bootstrap_guards() {
    let gate = Arc::new(WebBootstrapGate::new(|| json!({ "control_token": "sec-abc" })));
    let app = build_web_shell_router(mock_assets(), Arc::clone(&gate), Arc::new(ServerSecurityConfig::with_token("test")));

    let idx = app
        .clone()
        .oneshot(axum::http::Request::builder().uri("/").body(Body::empty()).unwrap())
        .await
        .unwrap();
    assert_eq!(idx.status(), StatusCode::OK);
    assert_eq!(
        idx.headers().get(header::CONTENT_TYPE).unwrap(),
        "text/html; charset=utf-8"
    );
    assert_eq!(idx.headers().get(header::CACHE_CONTROL).unwrap(), "no-store");

    let js = app
        .clone()
        .oneshot(
            axum::http::Request::builder()
                .uri("/assets/app.js")
                .body(Body::empty())
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(js.status(), StatusCode::OK);
    assert_eq!(
        js.headers().get(header::CONTENT_TYPE).unwrap(),
        "application/javascript; charset=utf-8"
    );
    assert_eq!(
        js.headers().get(header::CACHE_CONTROL).unwrap(),
        "public, max-age=31536000, immutable"
    );

    let trav = app
        .clone()
        .oneshot(
            axum::http::Request::builder()
                .uri("/../secret")
                .body(Body::empty())
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(trav.status(), StatusCode::BAD_REQUEST);

    let api_miss = app
        .clone()
        .oneshot(
            axum::http::Request::builder()
                .uri("/api/does-not-exist")
                .body(Body::empty())
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(api_miss.status(), StatusCode::NOT_FOUND);

    let spa = app
        .clone()
        .oneshot(
            axum::http::Request::builder()
                .uri("/skills")
                .body(Body::empty())
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(spa.status(), StatusCode::OK);

    let code = gate.issue_launch_code();
    let bad_host = app
        .clone()
        .oneshot(
            axum::http::Request::builder()
                .method("POST")
                .uri("/_ui/bootstrap")
                .header(header::HOST, "192.168.1.9:18936")
                .header(header::CONTENT_TYPE, "application/json")
                .body(Body::from(format!(r#"{{"code":"{code}"}}"#)))
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(bad_host.status(), StatusCode::FORBIDDEN);

    let bad_query = app
        .clone()
        .oneshot(
            axum::http::Request::builder()
                .method("POST")
                .uri("/_ui/bootstrap?token=x")
                .header(header::HOST, "127.0.0.1:18936")
                .header(header::CONTENT_TYPE, "application/json")
                .body(Body::from(format!(r#"{{"code":"{code}"}}"#)))
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(bad_query.status(), StatusCode::UNAUTHORIZED);

    let ok = app
        .clone()
        .oneshot(
            axum::http::Request::builder()
                .method("POST")
                .uri("/_ui/bootstrap")
                .header(header::HOST, "127.0.0.1:18936")
                .header(header::ORIGIN, "http://127.0.0.1:18936")
                .header(header::CONTENT_TYPE, "application/json")
                .body(Body::from(format!(r#"{{"code":"{code}"}}"#)))
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(ok.status(), StatusCode::OK);
    let body = ok.into_body().collect().await.unwrap().to_bytes();
    let parsed: serde_json::Value = serde_json::from_slice(&body).unwrap();
    assert_eq!(parsed["control_token"], "sec-abc");

    let replay = app
        .oneshot(
            axum::http::Request::builder()
                .method("POST")
                .uri("/_ui/bootstrap")
                .header(header::HOST, "127.0.0.1:18936")
                .header(header::CONTENT_TYPE, "application/json")
                .body(Body::from(format!(r#"{{"code":"{code}"}}"#)))
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(replay.status(), StatusCode::UNAUTHORIZED);
}
