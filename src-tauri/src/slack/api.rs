//! Slack's Web API over HTTP, for one token.

use std::collections::HashMap;
use std::io::ErrorKind;
use std::time::{Duration, Instant};

use serde_json::Value;
use ureq::tls::{RootCerts, TlsConfig};
use ureq::Timeout;

pub const URL: &str = "https://slack.com/api";
const TIMEOUT: Duration = Duration::from_secs(20);

pub struct Api {
    url: String,
    token: String,
    agent: ureq::Agent,
    /// Slack limits each method separately.
    blocked: HashMap<String, Instant>,
}

pub enum CallError {
    /// The request never reached Slack.
    Unreached(String),
    /// The connection broke, so nobody knows what Slack did.
    Network(String),
    Busy(u64),
    Slack(String),
}

impl Api {
    pub fn new(url: &str, token: &str) -> Self {
        let agent = ureq::Agent::config_builder()
            .timeout_global(Some(TIMEOUT))
            .http_status_as_error(false)
            .max_redirects(0)
            .proxy(crate::network::proxy())
            .tls_config(
                TlsConfig::builder()
                    .root_certs(RootCerts::PlatformVerifier)
                    .build(),
            )
            .build()
            .into();
        Self {
            url: url.to_string(),
            token: token.to_string(),
            agent,
            blocked: HashMap::new(),
        }
    }

    /// Returns the response body and the scopes of the token.
    pub fn get(
        &mut self,
        method: &str,
        query: &[(&str, &str)],
    ) -> Result<(Value, String), CallError> {
        self.wait_over(method)?;
        let response = self
            .agent
            .get(format!("{}/{method}", self.url))
            .query_pairs(query.iter().copied().filter(|(_, value)| !value.is_empty()))
            .header("Authorization", format!("Bearer {}", self.token))
            .call();
        self.read(method, response)
    }

    /// Never tries twice.
    pub fn post(&mut self, method: &str, body: &Value) -> Result<Value, CallError> {
        self.wait_over(method)?;
        let response = self
            .agent
            .post(format!("{}/{method}", self.url))
            .header("Authorization", format!("Bearer {}", self.token))
            .content_type("application/json; charset=utf-8")
            .send(body.to_string());
        self.read(method, response).map(|(body, _)| body)
    }

    fn wait_over(&self, method: &str) -> Result<(), CallError> {
        if let Some(until) = self.blocked.get(method) {
            let left = until.saturating_duration_since(Instant::now());
            if !left.is_zero() {
                return Err(CallError::Busy(left.as_secs() + 1));
            }
        }
        Ok(())
    }

    fn read(
        &mut self,
        method: &str,
        response: Result<ureq::http::Response<ureq::Body>, ureq::Error>,
    ) -> Result<(Value, String), CallError> {
        let mut response = response.map_err(|err| {
            let unreached = match &err {
                ureq::Error::HostNotFound
                | ureq::Error::ConnectionFailed
                | ureq::Error::Timeout(Timeout::Resolve | Timeout::Connect) => true,
                ureq::Error::Io(err) => err.kind() == ErrorKind::ConnectionRefused,
                _ => false,
            };
            match unreached {
                true => CallError::Unreached(err.to_string()),
                false => CallError::Network(err.to_string()),
            }
        })?;
        let header = |name: &str| {
            let value = response.headers().get(name)?;
            Some(value.to_str().ok()?.to_string())
        };
        if response.status() == 429 {
            let seconds = header("retry-after")
                .and_then(|value| value.parse().ok())
                .unwrap_or(60);
            self.blocked.insert(
                method.to_string(),
                Instant::now() + Duration::from_secs(seconds),
            );
            return Err(CallError::Busy(seconds));
        }
        let scopes = header("x-oauth-scopes").unwrap_or_default();
        let bytes = response
            .body_mut()
            .read_to_vec()
            .map_err(|err| CallError::Network(err.to_string()))?;
        let body: Value = serde_json::from_slice(&bytes)
            .map_err(|_| CallError::Network(format!("HTTP {}", response.status())))?;
        if body["ok"] != true {
            return Err(CallError::Slack(text(&body, "error").to_string()));
        }
        Ok((body, scopes))
    }
}

impl From<CallError> for String {
    fn from(error: CallError) -> Self {
        match error {
            CallError::Unreached(reason) | CallError::Network(reason) => {
                format!("Slack에 연결하지 못했습니다: {reason}")
            }
            CallError::Busy(seconds) => {
                format!("Slack 요청 한도에 걸렸습니다. {seconds}초 뒤에 다시 됩니다.")
            }
            CallError::Slack(code) => match code.as_str() {
                "invalid_auth" | "not_authed" | "token_revoked" | "token_expired"
                | "account_inactive" => {
                    "Slack 토큰을 더는 쓸 수 없습니다. 연결을 끊고 새 토큰을 넣어 주세요."
                        .to_string()
                }
                "not_in_channel" | "channel_not_found" => {
                    "앱이 이 채널에 없습니다. Slack 채널에서 앱을 초대해 주세요.".to_string()
                }
                _ => format!("Slack 오류: {code}"),
            },
        }
    }
}

/// Why a token was refused, and the shortest way to a right one. Taking rights away from an app is
/// slow: Slack keeps some of them locked while the app listens to events.
pub fn wrong_app(why: &str, scopes: &[&str]) -> String {
    format!(
        "이 토큰은 {why} 연결하지 않았습니다: {}. 권한을 하나씩 고치지 말고, 이 창의 manifest로 Slack 앱을 새로 만들어 그 토큰을 넣어 주세요.",
        scopes.join(", ")
    )
}

/// The scopes named in the header of an answer.
pub fn granted(scopes: &str) -> Vec<&str> {
    let scopes = scopes.split(',').map(str::trim);
    scopes.filter(|scope| !scope.is_empty()).collect()
}

pub fn escape(text: &str) -> String {
    text.replace('&', "&amp;")
        .replace('<', "&lt;")
        .replace('>', "&gt;")
}

pub fn text<'a>(value: &'a Value, key: &str) -> &'a str {
    value[key].as_str().unwrap_or_default()
}

pub fn list<'a>(value: &'a Value, key: &str) -> &'a [Value] {
    value[key].as_array().map_or(&[], Vec::as_slice)
}
