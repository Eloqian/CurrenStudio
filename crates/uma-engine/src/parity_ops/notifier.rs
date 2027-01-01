use crate::ExtendedAlertTopic;
use crate::parity_ops::notice_text::default_topic_title;
use reqwest::Url;
use crate::http_client::{client_for, is_loopback_host};
use serde::{Deserialize, Serialize};
use std::time::Duration;
use uma_core::NotificationConfig;

pub const PUSHPLUS_ENDPOINT: &str = "https://www.pushplus.plus/send";
const REQUEST_TIMEOUT: Duration = Duration::from_secs(10);

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum AlertKind {
    ThreeStarFactor,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct EventAlert {
    pub kind: AlertKind,
    pub title: String,
    pub body: String,
    pub timestamp_ms: u64,
}

/// One dispatcher per account session. Occurrence keys stay local.
#[derive(Default)]
pub struct CommittedAlerts {
    dispatched: std::collections::BTreeSet<(ExtendedAlertTopic, String)>,
}

#[derive(Serialize)]
struct Notice<'a> {
    kind: ExtendedAlertTopic,
    title: &'a str,
    body: &'a str,
    timestamp_ms: u64,
}

#[derive(Serialize)]
struct PushPlusPayload<'a> {
    token: &'a str,
    title: &'a str,
    content: &'a str,
    template: &'static str,
}

#[derive(Deserialize)]
struct PushPlusReply {
    code: Option<i64>,
    msg: Option<String>,
}

impl CommittedAlerts {
    /// Delivers a committed alert at most once per `(topic, occurrence)`.
    pub async fn dispatch(
        &mut self,
        notifier: &WebhookNotifier,
        topic: ExtendedAlertTopic,
        occurrence: &str,
        body: &str,
        timestamp_ms: u64,
        lifecycle_opt_in: bool,
    ) -> Result<bool, String> {
        self.dispatch_titled(
            notifier,
            topic,
            occurrence,
            default_topic_title(topic),
            body,
            timestamp_ms,
            lifecycle_opt_in,
        )
        .await
    }

    #[allow(clippy::too_many_arguments)]
    pub async fn dispatch_titled(
        &mut self,
        notifier: &WebhookNotifier,
        topic: ExtendedAlertTopic,
        occurrence: &str,
        title: &str,
        body: &str,
        timestamp_ms: u64,
        lifecycle_opt_in: bool,
    ) -> Result<bool, String> {
        use ExtendedAlertTopic::*;
        let cfg = &notifier.config;
        let enabled = match topic {
            RunSummary => cfg.notify_every_run_summary,
            ThreeStarFactor | FactorTargetReached => cfg.notify_3star_factor,
            _ => lifecycle_opt_in,
        };
        if !enabled || !WebhookNotifier::has_channel(cfg) {
            return Ok(false);
        }
        if occurrence.trim().is_empty() {
            return Err("missing committed alert identity".into());
        }
        if !self.dispatched.insert((topic, occurrence.to_owned())) {
            return Ok(false);
        }
        notifier
            .deliver_all(
                topic,
                title,
                body,
                &Notice {
                    kind: topic,
                    title,
                    body,
                    timestamp_ms,
                },
            )
            .await
    }
}

pub struct WebhookNotifier {
    config: NotificationConfig,
    pushplus_endpoint: String,
}

pub fn validate_pushplus_token(raw: &str) -> Result<&str, &'static str> {
    let trimmed = raw.trim();
    if trimmed.is_empty() {
        return Err("PushPlus token 不能为空");
    }
    if trimmed.len() > 128 || trimmed.chars().any(|c| c.is_whitespace() || c.is_control()) {
        return Err("PushPlus token 格式不正确，请不要包含空格或换行");
    }
    Ok(trimmed)
}

pub fn validate_webhook_url(raw: &str) -> Result<Url, &'static str> {
    let url = Url::parse(raw.trim()).map_err(|_| "通知地址格式不正确")?;
    if !url.username().is_empty() || url.password().is_some() {
        return Err("通知地址不能包含用户名或密码");
    }
    let host = url.host_str().ok_or("通知地址缺少主机名")?;
    match url.scheme() {
        "https" => Ok(url),
        "http" if is_loopback_host(host) => Ok(url),
        "http" => Err("远程通知地址必须使用 https://，http:// 仅允许本机地址"),
        _ => Err("通知地址只支持 https:// 或本机 http://"),
    }
}

fn build_client(url: &Url) -> Result<reqwest::Client, String> {
    client_for(url)
        .timeout(REQUEST_TIMEOUT)
        .redirect(reqwest::redirect::Policy::none())
        .build()
        .map_err(|e| format!("初始化网络客户端失败：{e}"))
}

impl WebhookNotifier {
    pub fn new(config: &NotificationConfig) -> Self {
        Self {
            config: config.clone(),
            pushplus_endpoint: PUSHPLUS_ENDPOINT.to_owned(),
        }
    }

    #[cfg(test)]
    pub(crate) fn with_pushplus_endpoint(
        config: &NotificationConfig,
        endpoint: impl Into<String>,
    ) -> Self {
        Self {
            config: config.clone(),
            pushplus_endpoint: endpoint.into(),
        }
    }

    pub fn has_channel(config: &NotificationConfig) -> bool {
        config
            .pushplus_token
            .as_deref()
            .is_some_and(|t| !t.trim().is_empty())
            || config
                .webhook_url
                .as_deref()
                .is_some_and(|u| !u.trim().is_empty())
    }

    fn pushplus_token(&self) -> Option<&str> {
        self.config
            .pushplus_token
            .as_deref()
            .map(str::trim)
            .filter(|t| !t.is_empty())
    }

    fn webhook_url(&self) -> Option<&str> {
        self.config
            .webhook_url
            .as_deref()
            .map(str::trim)
            .filter(|u| !u.is_empty())
    }

    /// Returns true only after every configured channel accepts the notification.
    pub async fn send(&self, alert: &EventAlert) -> Result<bool, String> {
        let enabled = match alert.kind {
            AlertKind::ThreeStarFactor => self.config.notify_3star_factor,
        };
        if !enabled || !Self::has_channel(&self.config) {
            return Ok(false);
        }
        self.deliver_all(ExtendedAlertTopic::ThreeStarFactor, &alert.title, &alert.body, alert).await
    }

    async fn deliver_all(
        &self,
        topic: ExtendedAlertTopic,
        title: &str,
        body: &str,
        webhook_payload: &impl Serialize,
    ) -> Result<bool, String> {
        let mut attempted = false;
        let mut errors = Vec::new();
        if let Some(token) = self.pushplus_token() {
            attempted = true;
            if let Err(err) = Self::deliver_pushplus(&self.pushplus_endpoint, token, title, body).await {
                let event = if topic == ExtendedAlertTopic::RunSummary {
                    "PushPlus run summary not confirmed"
                } else { "PushPlus notification not confirmed" };
                tracing::warn!(public_event = event, "PushPlus notification delivery failed");
                errors.push(err);
            } else if topic == ExtendedAlertTopic::RunSummary {
                tracing::info!(public_event = "PushPlus accepted run summary");
            }
        }
        if let Some(url) = self.webhook_url() {
            attempted = true;
            if let Err(err) = Self::deliver_webhook(url, webhook_payload).await {
                tracing::warn!(%err, "webhook notification delivery failed");
                errors.push(err);
            }
        }
        if !attempted {
            return Ok(false);
        }
        if errors.is_empty() {
            Ok(true)
        } else {
            Err(errors.join("；"))
        }
    }

    async fn deliver_pushplus(
        endpoint: &str,
        token: &str,
        title: &str,
        content: &str,
    ) -> Result<(), String> {
        let token = validate_pushplus_token(token)?;
        let url = validate_webhook_url(endpoint)?;
        let client = build_client(&url)?;
        let payload = serde_json::to_vec(&PushPlusPayload {
            token,
            title,
            content,
            template: "txt",
        })
        .map_err(|e| e.to_string())?;
        let response = client
            .post(url)
            .header(reqwest::header::CONTENT_TYPE, "application/json")
            .body(payload)
            .send()
            .await
            .map_err(|e| {
                if e.is_timeout() {
                    "PushPlus 请求超时，请检查网络连接".to_owned()
                } else {
                    format!("无法连接 PushPlus：{e}")
                }
            })?;
        let status = response.status();
        let text = response.text().await.unwrap_or_default();
        if !status.is_success() {
            return Err(format!("PushPlus 返回 HTTP {status}"));
        }
        let parsed: PushPlusReply = serde_json::from_str(&text)
            .map_err(|_| "PushPlus 返回了无法识别的响应内容".to_owned())?;
        if parsed.code == Some(200) {
            return Ok(());
        }
        let code = parsed
            .code
            .map_or_else(|| "未知".to_owned(), |c| c.to_string());
        let msg = parsed
            .msg
            .as_deref()
            .map(str::trim)
            .filter(|m| !m.is_empty())
            .unwrap_or("请检查 token 是否正确或已激活消息");
        let safe_msg = msg.replace(token, "***");
        Err(format!("PushPlus 推送失败（{code}）：{safe_msg}"))
    }

    async fn deliver_webhook(url: &str, payload: &impl Serialize) -> Result<(), String> {
        let parsed = validate_webhook_url(url)?;
        let client = build_client(&parsed)?;
        let body = serde_json::to_vec(payload).map_err(|e| e.to_string())?;
        let response = client
            .post(parsed)
            .header(reqwest::header::CONTENT_TYPE, "application/json")
            .body(body)
            .send()
            .await
            .map_err(|e| {
                if e.is_timeout() {
                    "Webhook 请求超时".to_owned()
                } else {
                    format!("Webhook 连接失败：{e}")
                }
            })?;
        if response.status().is_success() {
            Ok(())
        } else {
            Err(format!("Webhook 返回 {}", response.status()))
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use axum::{Json, Router, http::StatusCode, routing::post};
    use serde_json::{Value, json};
    use tokio::net::TcpListener;

    #[tokio::test]
    async fn committed_notices_deliver_titled_payloads_and_deduplicate() {
        use ExtendedAlertTopic::*;
        let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
        let addr = listener.local_addr().unwrap();
        let (tx, mut rx) = tokio::sync::mpsc::unbounded_channel::<Value>();
        let app = Router::new().route(
            "/events",
            post(move |Json(payload): Json<Value>| {
                let tx = tx.clone();
                async move {
                    let is_err = payload["kind"] == "error";
                    tx.send(payload).unwrap();
                    if is_err {
                        StatusCode::SERVICE_UNAVAILABLE
                    } else {
                        StatusCode::NO_CONTENT
                    }
                }
            }),
        );
        let server = tokio::spawn(async move { axum::serve(listener, app).await.unwrap() });
        let mut cfg = NotificationConfig {
            webhook_url: Some(format!("http://{addr}/events")),
            notify_3star_factor: true,
            ..Default::default()
        };
        let mut events = CommittedAlerts::default();
        let mut notifier = WebhookNotifier::new(&cfg);
        let summary = crate::format_run_summary(&crate::RunSummaryInput::default());
        assert!(!events.dispatch(&notifier, RunSummary, "r", &summary, 1, true).await.unwrap());
        assert!(!events.dispatch(&notifier, Paused, "r", "paused", 1, false).await.unwrap());
        cfg.notify_every_run_summary = true;
        notifier = WebhookNotifier::new(&cfg);
        for topic in [
            RunSummary,
            ThreeStarFactor,
            FactorTargetReached,
            DailyComplete,
            BatchComplete,
            Paused,
            Error,
        ] {
            let result = events.dispatch(&notifier, topic, "r", &summary, 2, true).await;
            let message = rx.recv().await.unwrap();
            assert_eq!(message["kind"], serde_json::to_value(topic).unwrap());
            assert_eq!(message["title"], default_topic_title(topic));
            assert_eq!(message["body"], summary);
            if topic == Error {
                assert!(result.unwrap_err().contains("503"));
            } else {
                assert!(result.unwrap());
            }
            assert!(!events.dispatch(&notifier, topic, "r", &summary, 3, true).await.unwrap());
        }
        server.abort();
    }

    #[tokio::test]
    async fn pushplus_checks_json_code_and_redacts_token_on_error() {
        let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
        let addr = listener.local_addr().unwrap();
        let (tx, mut rx) = tokio::sync::mpsc::unbounded_channel::<Value>();
        let app = Router::new().route(
            "/send",
            post(move |Json(payload): Json<Value>| {
                let tx = tx.clone();
                async move {
                    let token = payload["token"].as_str().unwrap_or("").to_owned();
                    tx.send(payload).unwrap();
                    if token == "good-token" {
                        Json(json!({"code": 200, "msg": "请求成功", "data": "id-1"}))
                    } else {
                        Json(json!({"code": 900, "msg": format!("无效token: {token}")}))
                    }
                }
            }),
        );
        let server = tokio::spawn(async move { axum::serve(listener, app).await.unwrap() });
        let endpoint = format!("http://{addr}/send");
        let alert = EventAlert {
            kind: AlertKind::ThreeStarFactor,
            title: "测试标题".into(),
            body: "测试正文".into(),
            timestamp_ms: 1,
        };
        let ok_cfg = NotificationConfig {
            pushplus_token: Some(" good-token ".into()),
            notify_3star_factor: true,
            ..Default::default()
        };
        assert!(
            WebhookNotifier::with_pushplus_endpoint(&ok_cfg, &endpoint)
                .send(&alert)
                .await
                .unwrap()
        );
        let received = rx.recv().await.unwrap();
        assert_eq!(received["token"], "good-token");
        assert_eq!(received["title"], "测试标题");
        assert_eq!(received["content"], "测试正文");
        assert_eq!(received["template"], "txt");

        let cfg = NotificationConfig { notify_every_run_summary: true, ..ok_cfg };
        let notifier = WebhookNotifier::with_pushplus_endpoint(&cfg, &endpoint);
        let mut notices = CommittedAlerts::default();
        let summary = ExtendedAlertTopic::RunSummary;
        assert!(notices.dispatch(&notifier, summary, "run", "completed", 2, false).await.unwrap());
        assert_eq!(rx.recv().await.unwrap()["content"], "completed");
        assert!(!notices.dispatch(&notifier, summary, "run", "completed", 3, false).await.unwrap());
        assert!(rx.try_recv().is_err());

        let bad_cfg = NotificationConfig {
            pushplus_token: Some("secret-bad-token".into()),
            notify_3star_factor: true,
            ..Default::default()
        };
        let err = WebhookNotifier::with_pushplus_endpoint(&bad_cfg, &endpoint)
            .send(&alert)
            .await
            .unwrap_err();
        assert!(err.contains("900") && !err.contains("secret-bad-token"), "{err}");
        server.abort();
    }

    #[test]
    fn webhook_allows_remote_https_and_loopback_http_only() {
        for url in [
            "http://localhost/events",
            "http://127.0.0.1:8123/",
            "http://[::1]:9999/",
            "https://www.pushplus.plus/send",
            "https://hooks.example.com/uma",
            "https://127.0.0.1:8443/hook",
        ] {
            assert!(validate_webhook_url(url).is_ok(), "{url}");
        }
        for url in [
            "http://example.invalid/",
            "http://localhost.example.invalid/",
            "http://192.0.2.1/",
            "http://user@localhost/",
            "https://user:pass@example.com/",
            "ftp://example.com/",
            "http://localhost:65536/",
        ] {
            assert!(validate_webhook_url(url).is_err(), "{url}");
        }
    }

    #[test]
    fn pushplus_token_rejects_empty_and_whitespace() {
        assert_eq!(validate_pushplus_token("  abc123  ").unwrap(), "abc123");
        for bad in ["", "   ", "has space", "line\nbreak"] {
            assert!(validate_pushplus_token(bad).is_err(), "{bad:?}");
        }
    }
}
