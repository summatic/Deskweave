use std::collections::{HashMap, HashSet};
use std::time::{Duration, Instant};

use serde::Serialize;
use serde_json::Value;
use ureq::tls::{RootCerts, TlsConfig};

use super::SlackChannel;

const API: &str = "https://slack.com/api";
const TIMEOUT: Duration = Duration::from_secs(20);
const PAGE: &str = "50";
const SCOPES: [&str; 5] = [
    "channels:read",
    "channels:history",
    "groups:read",
    "groups:history",
    "users:read",
];

#[derive(Debug, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Message {
    ts: String,
    author: String,
    /// The app that posted for a person, for example an agent signed in to that person's account.
    via: Option<String>,
    /// Slack's own markup, with names filled in: `<@U1|name>`.
    text: String,
    files: Vec<String>,
    replies: u64,
    link: String,
}

#[derive(Debug, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Page {
    /// Oldest first.
    messages: Vec<Message>,
    has_more: bool,
}

struct User {
    name: String,
    is_bot: bool,
}

pub struct Client {
    api: String,
    token: String,
    agent: ureq::Agent,
    pub team: String,
    team_url: String,
    users: HashMap<String, User>,
    /// Slack limits each method separately.
    blocked: HashMap<String, Instant>,
}

impl Client {
    pub fn connect(token: &str) -> Result<Self, String> {
        Self::connect_to(API, token)
    }

    pub fn connect_to(api: &str, token: &str) -> Result<Self, String> {
        let token = token.trim();
        if !token.starts_with("xoxb-") {
            return Err("xoxb-로 시작하는 Bot User OAuth Token을 넣어 주세요.".to_string());
        }
        let agent = ureq::Agent::config_builder()
            .timeout_global(Some(TIMEOUT))
            .http_status_as_error(false)
            .max_redirects(0)
            .tls_config(
                TlsConfig::builder()
                    .root_certs(RootCerts::PlatformVerifier)
                    .build(),
            )
            .build()
            .into();
        let mut client = Self {
            api: api.to_string(),
            token: token.to_string(),
            agent,
            team: String::new(),
            team_url: String::new(),
            users: HashMap::new(),
            blocked: HashMap::new(),
        };
        let (identity, scopes) = client.call("auth.test", &[])?;
        check_scopes(&scopes)?;
        client.team = text(&identity, "team").to_string();
        client.team_url = text(&identity, "url").to_string();
        Ok(client)
    }

    /// The channels the user invited the app to.
    pub fn invited_channels(&mut self) -> Result<Vec<SlackChannel>, String> {
        let mut channels = Vec::new();
        let mut cursor = String::new();
        loop {
            let (body, _) = self.call(
                "users.conversations",
                &[
                    ("types", "public_channel,private_channel"),
                    ("exclude_archived", "true"),
                    ("limit", "200"),
                    ("cursor", &cursor),
                ],
            )?;
            channels.extend(list(&body, "channels").iter().map(|channel| SlackChannel {
                id: text(channel, "id").to_string(),
                name: text(channel, "name").to_string(),
            }));
            cursor = text(&body["response_metadata"], "next_cursor").to_string();
            if cursor.is_empty() {
                return Ok(channels);
            }
        }
    }

    /// The newest messages, or the ones just before `before`.
    pub fn messages(&mut self, channel: &str, before: Option<&str>) -> Result<Page, String> {
        let mut query = vec![("channel", channel), ("limit", PAGE)];
        query.extend(before.map(|ts| ("latest", ts)));
        let (body, _) = self.call("conversations.history", &query)?;
        let mut page = self.page(channel, &body)?;
        page.messages.reverse();
        Ok(page)
    }

    pub fn replies(&mut self, channel: &str, thread: &str) -> Result<Vec<Message>, String> {
        let mut messages = Vec::new();
        let mut cursor = String::new();
        loop {
            let (body, _) = self.call(
                "conversations.replies",
                &[
                    ("channel", channel),
                    ("ts", thread),
                    ("limit", "200"),
                    ("cursor", &cursor),
                ],
            )?;
            messages.extend(self.page(channel, &body)?.messages);
            cursor = text(&body["response_metadata"], "next_cursor").to_string();
            if cursor.is_empty() {
                // Slack puts the message that started the thread first.
                messages.retain(|message| message.ts != thread);
                return Ok(messages);
            }
        }
    }

    fn page(&mut self, channel: &str, body: &Value) -> Result<Page, String> {
        let raw: Vec<(&Value, String)> = list(body, "messages")
            .iter()
            .map(|message| (message, body_text(message)))
            .collect();
        let ids: HashSet<&str> = raw
            .iter()
            .flat_map(|(message, body)| mentioned(body).chain(message["user"].as_str()))
            .collect();
        for id in ids {
            self.load_user(id)?;
        }
        Ok(Page {
            messages: raw
                .iter()
                .map(|(message, body)| self.message(channel, message, body))
                .collect(),
            has_more: body["has_more"].as_bool().unwrap_or(false),
        })
    }

    fn load_user(&mut self, id: &str) -> Result<(), String> {
        if self.users.contains_key(id) {
            return Ok(());
        }
        let user = match self.call("users.info", &[("user", id)]) {
            Ok((body, _)) => {
                let user = &body["user"];
                User {
                    name: [
                        text(&user["profile"], "display_name"),
                        text(&user["profile"], "real_name"),
                        text(user, "name"),
                        id,
                    ]
                    .into_iter()
                    .find(|name| !name.is_empty())
                    .unwrap_or(id)
                    .to_string(),
                    is_bot: user["is_bot"].as_bool().unwrap_or(false),
                }
            }
            Err(CallError::Slack(code)) if code == "user_not_found" => User {
                name: id.to_string(),
                is_bot: false,
            },
            Err(err) => return Err(err.into()),
        };
        self.users.insert(id.to_string(), user);
        Ok(())
    }

    fn message(&self, channel: &str, raw: &Value, body: &str) -> Message {
        let ts = text(raw, "ts");
        let app = [text(raw, "username"), text(&raw["bot_profile"], "name")]
            .into_iter()
            .find(|name| !name.is_empty());
        let user = raw["user"].as_str().and_then(|id| self.users.get(id));
        let (author, via) = match (user, app) {
            (Some(user), app) if !user.is_bot => (user.name.as_str(), app),
            (_, Some(app)) => (app, None),
            (Some(user), None) => (user.name.as_str(), None),
            (None, None) => ("알 수 없음", None),
        };
        Message {
            ts: ts.to_string(),
            author: author.to_string(),
            via: via.map(str::to_string),
            text: self.name_mentions(body),
            files: list(raw, "files")
                .iter()
                .map(|file| text(file, "name").to_string())
                .collect(),
            replies: raw["reply_count"].as_u64().unwrap_or(0),
            link: format!(
                "{}archives/{channel}/p{}",
                self.team_url,
                ts.replace('.', "")
            ),
        }
    }

    fn name_mentions(&self, text: &str) -> String {
        let mut parts = text.split("<@");
        let mut named = parts.next().unwrap_or_default().to_string();
        for part in parts {
            let end = part.find(['>', '|']).unwrap_or(part.len());
            let (id, rest) = part.split_at(end);
            let name = self.users.get(id).map_or(id, |user| &user.name);
            let rest = rest.split_once('>').map_or("", |(_, rest)| rest);
            named += &format!("<@{id}|{}>{rest}", escape(name));
        }
        named
    }

    /// Returns the response body and the scopes of the token.
    fn call(&mut self, method: &str, query: &[(&str, &str)]) -> Result<(Value, String), CallError> {
        if let Some(until) = self.blocked.get(method) {
            let left = until.saturating_duration_since(Instant::now());
            if !left.is_zero() {
                return Err(CallError::Busy(left.as_secs() + 1));
            }
        }
        let mut response = self
            .agent
            .get(format!("{}/{method}", self.api))
            .query_pairs(query.iter().copied().filter(|(_, value)| !value.is_empty()))
            .header("Authorization", format!("Bearer {}", self.token))
            .call()
            .map_err(|err| CallError::Network(err.to_string()))?;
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

enum CallError {
    Network(String),
    Busy(u64),
    Slack(String),
}

impl From<CallError> for String {
    fn from(error: CallError) -> Self {
        match error {
            CallError::Network(reason) => format!("Slack에 연결하지 못했습니다: {reason}"),
            CallError::Busy(seconds) => {
                format!("Slack 요청 한도에 걸렸습니다. {seconds}초 뒤에 다시 읽습니다.")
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

fn check_scopes(granted: &str) -> Result<(), String> {
    let granted: Vec<&str> = granted
        .split(',')
        .map(str::trim)
        .filter(|scope| !scope.is_empty())
        .collect();
    let missing: Vec<&str> = SCOPES
        .into_iter()
        .filter(|scope| !granted.contains(scope))
        .collect();
    if !missing.is_empty() {
        return Err(format!("앱에 권한이 부족합니다: {}", missing.join(", ")));
    }
    let extra: Vec<&str> = granted
        .into_iter()
        .filter(|scope| !SCOPES.contains(scope))
        .collect();
    if !extra.is_empty() {
        return Err(format!(
            "읽기에 필요 없는 권한이 있어 연결하지 않았습니다: {}",
            extra.join(", ")
        ));
    }
    Ok(())
}

/// Apps often put the full message in blocks or attachments and only a summary in `text`.
fn body_text(message: &Value) -> String {
    let own = text(message, "text");
    let mut parts: Vec<&str> = Vec::new();
    for block in list(message, "blocks") {
        match text(block, "type") {
            "rich_text" => parts.push(own),
            "markdown" => parts.push(text(block, "text")),
            "header" | "section" => {
                parts.push(text(&block["text"], "text"));
                parts.extend(
                    list(block, "fields")
                        .iter()
                        .map(|field| text(field, "text")),
                );
            }
            "context" => {
                parts.extend(
                    list(block, "elements")
                        .iter()
                        .map(|item| text(item, "text")),
                );
            }
            _ => {}
        }
    }
    if parts.iter().all(|part| part.is_empty()) {
        parts = vec![own];
    }
    for attachment in list(message, "attachments") {
        let before = parts.len();
        parts.extend(["pretext", "title", "text"].map(|key| text(attachment, key)));
        if parts[before..].iter().all(|part| part.is_empty()) {
            parts.push(text(attachment, "fallback"));
        }
    }
    parts.retain(|part| !part.is_empty());
    parts.dedup();
    parts.join("\n")
}

fn mentioned(text: &str) -> impl Iterator<Item = &str> {
    text.split("<@")
        .skip(1)
        .filter_map(|part| part.split(['>', '|']).next())
}

fn escape(text: &str) -> String {
    text.replace('&', "&amp;")
        .replace('<', "&lt;")
        .replace('>', "&gt;")
}

fn text<'a>(value: &'a Value, key: &str) -> &'a str {
    value[key].as_str().unwrap_or_default()
}

fn list<'a>(value: &'a Value, key: &str) -> &'a [Value] {
    value[key].as_array().map_or(&[], Vec::as_slice)
}
