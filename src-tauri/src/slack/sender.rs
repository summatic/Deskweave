//! Writes to Slack, with a token of its own that can do nothing else. Messages appear under the name
//! of the person who installed the app, marked as sent with it.

use serde_json::json;

use super::api::{self, escape, granted, text, Api, CallError};

/// Slack splits or shortens longer messages.
pub const MOST_CHARS: usize = 4_000;

pub struct Sender {
    api: Api,
    /// Whose name the messages carry.
    pub user: String,
    pub team_id: String,
    team_url: String,
}

pub enum Failed {
    /// Certainly not in the channel.
    NotSent(String),
    /// It may be in the channel.
    Unknown(String),
}

impl Sender {
    pub fn connect(token: &str) -> Result<Self, String> {
        Self::connect_to(api::URL, token)
    }

    pub fn connect_to(url: &str, token: &str) -> Result<Self, String> {
        let token = token.trim();
        if !token.starts_with("xoxp-") {
            return Err("xoxp-로 시작하는 User OAuth Token을 넣어 주세요.".to_string());
        }
        let mut api = Api::new(url, token);
        let (identity, scopes) = api.get("auth.test", &[])?;
        let scopes = granted(&scopes);
        if !scopes.contains(&"chat:write") {
            return Err("앱에 권한이 부족합니다: chat:write".to_string());
        }
        // Slack adds `identify` to every user token.
        let extra: Vec<&str> = scopes
            .into_iter()
            .filter(|scope| !["chat:write", "identify"].contains(scope))
            .collect();
        if !extra.is_empty() {
            return Err(format!(
                "보내기에 필요 없는 권한이 있어 연결하지 않았습니다: {}",
                extra.join(", ")
            ));
        }
        Ok(Self {
            api,
            user: text(&identity, "user").to_string(),
            team_id: text(&identity, "team_id").to_string(),
            team_url: text(&identity, "url").to_string(),
        })
    }

    /// Returns the link to the message. `text` is plain: it cannot mention anybody else.
    pub fn send(
        &mut self,
        channel: &str,
        agent: &str,
        name: &str,
        text: &str,
    ) -> Result<String, Failed> {
        let body = json!({
            "channel": channel,
            "text": addressed(agent, name, text),
            "unfurl_links": false,
            "unfurl_media": false,
        });
        match self.api.post("chat.postMessage", &body) {
            Ok(sent) => {
                let ts = api::text(&sent, "ts").replace('.', "");
                Ok(format!("{}archives/{channel}/p{ts}", self.team_url))
            }
            Err(CallError::Network(reason)) => Err(Failed::Unknown(format!(
                "Slack의 답을 받지 못했습니다: {reason}"
            ))),
            // Slack says that these may come after the message was posted.
            Err(CallError::Slack(code)) if code == "fatal_error" || code == "internal_error" => {
                Err(Failed::Unknown(format!("Slack 오류: {code}")))
            }
            Err(error) => Err(Failed::NotSent(error.into())),
        }
    }
}

/// Only a Slack user can be mentioned. An app that posts under a person's name is called by its name.
fn addressed(agent: &str, name: &str, text: &str) -> String {
    let text = escape(text);
    match agent.starts_with(['U', 'W']) {
        true => format!("<@{agent}> {text}"),
        false => format!("{}: {text}", escape(name)),
    }
}
