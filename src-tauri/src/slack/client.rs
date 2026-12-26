use std::collections::{HashMap, HashSet};

use serde::Serialize;
use serde_json::Value;

use super::api::{self, escape, granted, list, text, wrong_app, Api, CallError};
use super::SlackChannel;
use crate::language;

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
    pub(super) ts: String,
    /// See `Poster`.
    #[serde(skip)]
    pub(super) from: String,
    author: String,
    /// Where Slack keeps the picture of the author.
    photo: Option<String>,
    /// The app that posted for a person, for example an agent signed in to that person's account.
    via: Option<String>,
    /// Slack's own markup, with names filled in: `<@U1|name>`.
    pub(super) text: String,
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
    photo: Option<String>,
    is_bot: bool,
}

/// A bot or app that writes in a channel. `id` is that of its Slack user, or of the app if it posts
/// under a person's name.
#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct Poster {
    pub id: String,
    pub name: String,
}

pub struct Client {
    api: Api,
    pub team: String,
    pub team_id: String,
    team_url: String,
    /// The user and the bot ID of this app itself.
    own: [String; 2],
    users: HashMap<String, User>,
}

impl Client {
    pub fn connect(token: &str) -> Result<Self, String> {
        Self::connect_to(api::URL, token)
    }

    pub fn connect_to(url: &str, token: &str) -> Result<Self, String> {
        let token = token.trim();
        if !token.starts_with("xoxb-") {
            return Err("xoxb-로 시작하는 Bot User OAuth Token을 넣어 주세요.".to_string());
        }
        let mut api = Api::new(url, token);
        let (identity, scopes) = api.get("auth.test", &[])?;
        check_scopes(&scopes)?;
        let own = |key| text(&identity, key).to_string();
        Ok(Self {
            api,
            team: own("team"),
            team_id: own("team_id"),
            team_url: own("url"),
            own: [own("user_id"), own("bot_id")],
            users: HashMap::new(),
        })
    }

    /// Whether Slack still answers this token.
    pub fn check(&mut self) -> Result<(), String> {
        self.api.get("auth.test", &[])?;
        Ok(())
    }

    /// The channels the user invited the app to.
    pub fn invited_channels(&mut self) -> Result<Vec<SlackChannel>, String> {
        let mut channels = Vec::new();
        let mut cursor = String::new();
        loop {
            let (body, _) = self.api.get(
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
        let (body, _) = self.api.get("conversations.history", &query)?;
        let mut page = self.page(channel, &body)?;
        page.messages.reverse();
        Ok(page)
    }

    pub fn replies(&mut self, channel: &str, thread: &str) -> Result<Vec<Message>, String> {
        let mut messages = Vec::new();
        let mut cursor = String::new();
        loop {
            let (body, _) = self.api.get(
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

    /// The bots in a channel and the apps that posted there lately, without this app.
    pub fn posters(&mut self, channel: &str) -> Result<Vec<Poster>, String> {
        // The first page is enough: channels for agents are small.
        let (members, _) = self.api.get(
            "conversations.members",
            &[("channel", channel), ("limit", "100")],
        )?;
        let query = [("channel", channel), ("limit", PAGE)];
        let (body, _) = self.api.get("conversations.history", &query)?;
        let recent = list(&body, "messages");
        let writers = recent.iter().filter_map(|message| message["user"].as_str());
        let members = list(&members, "members").iter().filter_map(Value::as_str);
        let mut posters: Vec<Poster> = Vec::new();
        for id in members.chain(writers) {
            self.load_user(id)?;
            let user = &self.users[id];
            if user.is_bot {
                add(&mut posters, id, &user.name);
            }
        }
        for message in recent {
            let sender = self.sender(message);
            if message["user"].as_str() != Some(sender) {
                let name = app_name(message).unwrap_or(sender);
                add(&mut posters, sender, name);
            }
        }
        posters.retain(|poster| !poster.id.is_empty() && !self.own.contains(&poster.id));
        Ok(posters)
    }

    /// When each poster last wrote among the newest messages, as Slack's `ts`. Who answered in a
    /// thread counts with the time of the thread's last answer, which is all that this call tells.
    pub fn last_written(&mut self, channel: &str) -> Result<HashMap<String, String>, String> {
        let query = [("channel", channel), ("limit", PAGE)];
        let (body, _) = self.api.get("conversations.history", &query)?;
        let mut last: HashMap<String, String> = HashMap::new();
        for message in list(&body, "messages") {
            if let Some(id) = message["user"].as_str() {
                self.load_user(id)?;
            }
            let answered = list(message, "reply_users")
                .iter()
                .filter_map(Value::as_str);
            let answered = answered.map(|id| (id, text(message, "latest_reply")));
            let wrote = (self.sender(message), text(message, "ts"));
            for (id, ts) in answered.chain([wrote]) {
                let known = last.entry(id.to_string()).or_default();
                // The same number of digits, so the order of the texts is that of the times.
                if ts > known.as_str() {
                    *known = ts.to_string();
                }
            }
        }
        Ok(last)
    }

    /// The ID that tells who wrote a message: the bot's user, or the app that posted for a person.
    fn sender<'a>(&self, message: &'a Value) -> &'a str {
        let user = message["user"].as_str();
        let is_bot = |id| self.users.get(id).is_some_and(|user: &User| user.is_bot);
        match (user, message["bot_id"].as_str()) {
            (Some(user), _) if is_bot(user) => user,
            (_, Some(app)) => app,
            (user, None) => user.unwrap_or_default(),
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
        let user = match self.api.get("users.info", &[("user", id)]) {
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
                    photo: photo(&user["profile"]),
                    is_bot: user["is_bot"].as_bool().unwrap_or(false),
                }
            }
            Err(CallError::Slack(code)) if code == "user_not_found" => User {
                name: id.to_string(),
                photo: None,
                is_bot: false,
            },
            Err(err) => return Err(err.into()),
        };
        self.users.insert(id.to_string(), user);
        Ok(())
    }

    fn message(&self, channel: &str, raw: &Value, body: &str) -> Message {
        let ts = text(raw, "ts");
        let app = app_name(raw);
        let user = raw["user"].as_str().and_then(|id| self.users.get(id));
        let unknown = language::say("알 수 없음", &[]);
        let (author, via) = match (user, app) {
            (Some(user), app) if !user.is_bot => (user.name.as_str(), app),
            (_, Some(app)) => (app, None),
            (Some(user), None) => (user.name.as_str(), None),
            (None, None) => (unknown.as_str(), None),
        };
        let own = user.and_then(|user| user.photo.clone());
        let photo = match user {
            Some(user) if !user.is_bot => own,
            _ => photo(&raw["bot_profile"]["icons"]).or(own),
        };
        Message {
            ts: ts.to_string(),
            from: self.sender(raw).to_string(),
            author: author.to_string(),
            photo,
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
}

fn check_scopes(scopes: &str) -> Result<(), String> {
    let granted = granted(scopes);
    let missing: Vec<&str> = SCOPES
        .into_iter()
        .filter(|scope| !granted.contains(scope))
        .collect();
    if !missing.is_empty() {
        return Err(wrong_app("권한이 부족해", &missing));
    }
    let extra: Vec<&str> = granted
        .into_iter()
        .filter(|scope| !SCOPES.contains(scope))
        .collect();
    if !extra.is_empty() {
        return Err(wrong_app("읽기에 쓰지 않는 권한이 있어", &extra));
    }
    Ok(())
}

fn add(posters: &mut Vec<Poster>, id: &str, name: &str) {
    if !posters.iter().any(|poster| poster.id == id) {
        posters.push(Poster {
            id: id.to_string(),
            name: name.to_string(),
        });
    }
}

/// The page may load pictures only from here (`tauri.conf.json`). Slack's drawings for people without a
/// picture are elsewhere.
const PHOTOS: &str = "https://avatars.slack-edge.com/";

fn photo(sizes: &Value) -> Option<String> {
    let photo = text(sizes, "image_72");
    photo.starts_with(PHOTOS).then(|| photo.to_string())
}

fn app_name(message: &Value) -> Option<&str> {
    [
        text(message, "username"),
        text(&message["bot_profile"], "name"),
    ]
    .into_iter()
    .find(|name| !name.is_empty())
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
