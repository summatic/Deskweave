//! Runs the Slack client against a local stand-in for the Slack API with made-up messages.

use std::io::{BufRead, BufReader, Write};
use std::net::TcpListener;
use std::sync::{Arc, Mutex};
use std::thread;

use deskweave_lib::slack::{settings_folder, Client, Settings, SlackChannel};
use deskweave_lib::space::{Space, SpaceDirs};
use serde_json::{json, Value};

const READ_ONLY: &str = "channels:read,channels:history,groups:read,groups:history,users:read";

struct FakeSlack {
    url: String,
    /// Each request line, such as `GET /auth.test`.
    requests: Arc<Mutex<Vec<String>>>,
}

impl FakeSlack {
    fn start(scopes: &'static str) -> Self {
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let url = format!("http://{}", listener.local_addr().unwrap());
        let requests = Arc::new(Mutex::new(Vec::new()));
        let log = requests.clone();
        thread::spawn(move || {
            for stream in listener.incoming() {
                let mut stream = stream.unwrap();
                let mut lines = BufReader::new(stream.try_clone().unwrap()).lines();
                let request = lines.next().unwrap().unwrap();
                let headers: Vec<String> = lines
                    .map(|line| line.unwrap())
                    .take_while(|line| !line.is_empty())
                    .collect();
                let authorized = headers
                    .iter()
                    .any(|line| line.eq_ignore_ascii_case("authorization: bearer xoxb-test"));
                let target = request.trim_end_matches(" HTTP/1.1").to_string();
                let (status, body) = if authorized {
                    answer(&target)
                } else {
                    ("200 OK", json!({"ok": false, "error": "invalid_auth"}))
                };
                log.lock().unwrap().push(target);
                let body = body.to_string();
                write!(
                    stream,
                    "HTTP/1.1 {status}\r\nretry-after: 30\r\nx-oauth-scopes: {scopes}\r\n\
                     content-length: {}\r\nconnection: close\r\n\r\n{body}",
                    body.len()
                )
                .unwrap();
            }
        });
        Self { url, requests }
    }

    fn connect(&self) -> Client {
        Client::connect_to(&self.url, "xoxb-test").unwrap()
    }

    fn count(&self, method: &str) -> usize {
        let requests = self.requests.lock().unwrap();
        requests.iter().filter(|line| line.contains(method)).count()
    }
}

fn answer(target: &str) -> (&'static str, Value) {
    let ok = |body| ("200 OK", body);
    let has = |part: &str| target.contains(part);
    if has("/auth.test") {
        return ok(json!({"ok": true, "team": "테스트 팀", "url": "https://example.slack.com/"}));
    }
    if has("/users.conversations") {
        return ok(if has("cursor=next") {
            json!({"ok": true, "channels": [{"id": "C2", "name": "pickle"}]})
        } else {
            json!({"ok": true, "channels": [{"id": "C1", "name": "muse"}],
                "response_metadata": {"next_cursor": "next"}})
        });
    }
    if has("/users.info") {
        let user = if has("user=U1") {
            json!({"name": "han", "profile": {"display_name": "한 <석>"}})
        } else if has("user=UBOT") {
            json!({"name": "muse", "is_bot": true, "profile": {"real_name": "Muse 봇"}})
        } else {
            return ok(json!({"ok": false, "error": "user_not_found"}));
        };
        return ok(json!({"ok": true, "user": user}));
    }
    if has("/conversations.history") && has("channel=BUSY") {
        return (
            "429 Too Many Requests",
            json!({"ok": false, "error": "ratelimited"}),
        );
    }
    if has("/conversations.history") && has("latest=2.000000") {
        return ok(
            json!({"ok": true, "messages": [{"ts": "1.000000", "user": "U1", "text": "처음"}]}),
        );
    }
    if has("/conversations.history") {
        return ok(json!({"ok": true, "has_more": true, "messages": [
            {"ts": "5.000000", "username": "알림", "text": "", "attachments": [
                {"title": "예약", "text": "7시"}, {"fallback": "대체 글"}]},
            {"ts": "4.000000", "user": "U1", "bot_id": "B1", "bot_profile": {"name": "Muse"},
                "text": "내 이름으로 올린 글"},
            {"ts": "3.000000", "user": "UBOT", "bot_id": "B2", "bot_profile": {"name": "Muse 봇"},
                "text": "요약", "reply_count": 2, "blocks": [
                    {"type": "header", "text": {"type": "plain_text", "text": "보고"}},
                    {"type": "section", "text": {"type": "mrkdwn", "text": "<@U1> 확인"}}]},
            {"ts": "2.000000", "user": "U1", "text": "<@UBOT> &lt;안녕&gt; <@UGONE>",
                "blocks": [{"type": "rich_text"}], "files": [{"name": "표.png"}]}
        ]}));
    }
    if has("/conversations.replies") {
        return ok(json!({"ok": true, "messages": [
            {"ts": "3.000000", "user": "UBOT", "text": "요약"},
            {"ts": "3.100000", "user": "U1", "text": "고마워"}
        ]}));
    }
    ok(json!({"ok": false, "error": "unknown_method"}))
}

fn json_of(value: impl serde::Serialize) -> Value {
    serde_json::to_value(value).unwrap()
}

#[test]
fn shows_who_posted_and_the_full_text() {
    let slack = FakeSlack::start(READ_ONLY);
    let mut client = slack.connect();
    assert_eq!(client.team, "테스트 팀");

    let page = json_of(client.messages("C1", None).unwrap());
    let link = |ts: &str| format!("https://example.slack.com/archives/C1/p{ts}000000");
    assert_eq!(
        page,
        json!({"hasMore": true, "messages": [
            {"ts": "2.000000", "author": "한 <석>", "via": null, "replies": 0, "link": link("2"),
                "text": "<@UBOT|Muse 봇> &lt;안녕&gt; <@UGONE|UGONE>", "files": ["표.png"]},
            {"ts": "3.000000", "author": "Muse 봇", "via": null, "replies": 2, "link": link("3"),
                "text": "보고\n<@U1|한 &lt;석&gt;> 확인", "files": []},
            {"ts": "4.000000", "author": "한 <석>", "via": "Muse", "replies": 0, "link": link("4"),
                "text": "내 이름으로 올린 글", "files": []},
            {"ts": "5.000000", "author": "알림", "via": null, "replies": 0, "link": link("5"),
                "text": "예약\n7시\n대체 글", "files": []}
        ]})
    );

    client.messages("C1", None).unwrap();
    assert_eq!(slack.count("/users.info"), 3, "names are asked for once");

    let older = json_of(client.messages("C1", Some("2.000000")).unwrap());
    assert_eq!(older["messages"][0]["text"], "처음");
    assert_eq!(older["hasMore"], false);
}

#[test]
fn replies_leave_out_the_message_that_started_the_thread() {
    let mut client = FakeSlack::start(READ_ONLY).connect();
    let replies = json_of(client.replies("C1", "3.000000").unwrap());
    assert_eq!(replies.as_array().unwrap().len(), 1);
    assert_eq!(replies[0]["text"], "고마워");
}

#[test]
fn lists_every_page_of_invited_channels() {
    let mut client = FakeSlack::start(READ_ONLY).connect();
    let names: Vec<String> = client
        .invited_channels()
        .unwrap()
        .into_iter()
        .map(|channel| channel.name)
        .collect();
    assert_eq!(names, ["muse", "pickle"]);
}

#[test]
fn refuses_tokens_that_can_do_more_than_read() {
    let refuse = |scopes, token| {
        let slack = FakeSlack::start(scopes);
        Client::connect_to(&slack.url, token).err().unwrap()
    };
    let writes = "channels:read,channels:history,groups:read,groups:history,users:read,chat:write";
    assert!(refuse(writes, "xoxb-test").contains("chat:write"));
    assert!(refuse("channels:read", "xoxb-test").contains("users:read"));
    assert!(refuse(READ_ONLY, "xoxp-test").contains("xoxb-"));
    assert!(refuse(READ_ONLY, "xoxb-wrong").contains("새 토큰"));
}

#[test]
fn waits_as_long_as_slack_asks() {
    let slack = FakeSlack::start(READ_ONLY);
    let mut client = slack.connect();
    for _ in 0..3 {
        assert!(client.messages("BUSY", None).unwrap_err().contains("30초"));
    }
    assert_eq!(slack.count("/conversations.history"), 1);
    assert!(
        client.replies("C1", "3.000000").is_ok(),
        "other methods still work"
    );
}

#[test]
fn settings_survive_a_restart_and_name_the_allowed_channels() {
    let root = std::env::temp_dir().join(format!("deskweave-slack-{}", std::process::id()));
    assert_eq!(Settings::load(&root).unwrap(), Settings::default());
    let settings = Settings {
        enabled: true,
        team: Some("팀".to_string()),
        channels: vec![SlackChannel {
            id: "C1".to_string(),
            name: "muse".to_string(),
        }],
    };
    settings.save(&root).unwrap();
    let loaded = Settings::load(&root).unwrap();
    std::fs::remove_dir_all(&root).unwrap();
    assert_eq!(loaded, settings);
    assert!(loaded.require_channel("C1").is_ok());
    assert!(loaded.require_channel("C2").is_err());
}

#[test]
fn settings_of_earlier_versions_move_out_of_the_agents_reach() {
    let home = std::env::temp_dir().join(format!("dw-slack-move-{}", std::process::id()));
    let dirs = SpaceDirs::new(&home, Space::Personal);
    std::fs::create_dir_all(&dirs.root).unwrap();
    let before = dirs.root.join("slack.json");
    std::fs::write(&before, "{}").unwrap();
    assert_eq!(settings_folder(&dirs).unwrap(), dirs.settings);
    assert!(!before.exists() && dirs.settings.join("slack.json").exists());

    // What an agent puts there later is not taken over.
    std::fs::write(&before, "planted").unwrap();
    settings_folder(&dirs).unwrap();
    let kept = std::fs::read_to_string(dirs.settings.join("slack.json")).unwrap();
    assert_eq!(kept, "{}");
    std::fs::remove_dir_all(&home).unwrap();
}
