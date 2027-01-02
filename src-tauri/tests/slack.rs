//! Runs the Slack client against a local stand-in for the Slack API with made-up messages.

use std::io::{BufRead, BufReader, Read, Write};
use std::net::TcpListener;
use std::path::PathBuf;
use std::sync::{Arc, Mutex};
use std::thread;
use std::time::{Duration, Instant};

use deskweave_lib::core::talk::ChannelAnswer;
use deskweave_lib::desk::{From, Records, Turn, TurnState};
use deskweave_lib::evoroute::Agent;
use deskweave_lib::records::{Send, SendState, Span, Step, Store};
use deskweave_lib::slack::{
    settings_folder, Answers, ChannelAgent, Client, Connection, Decision, Post, Sender, Settings,
    SlackChannel, Watch,
};
use deskweave_lib::space::{Space, SpaceDirs};
use deskweave_lib::workflows::Choice;
use serde_json::{json, Value};

const READ_ONLY: &str = "channels:read,channels:history,groups:read,groups:history,users:read";

struct FakeSlack {
    url: String,
    /// Each request line, such as `GET /auth.test`.
    requests: Arc<Mutex<Vec<String>>>,
    /// The bodies of the messages that were posted.
    posted: Arc<Mutex<Vec<Value>>>,
}

impl FakeSlack {
    fn start(scopes: &'static str) -> Self {
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let url = format!("http://{}", listener.local_addr().unwrap());
        let requests = Arc::new(Mutex::new(Vec::new()));
        let log = requests.clone();
        let posted = Arc::new(Mutex::new(Vec::new()));
        let posts = posted.clone();
        thread::spawn(move || {
            for stream in listener.incoming() {
                let mut stream = stream.unwrap();
                let mut reader = BufReader::new(stream.try_clone().unwrap());
                let mut lines = reader.by_ref().lines();
                let request = lines.next().unwrap().unwrap();
                let headers: Vec<String> = lines
                    .map(|line| line.unwrap())
                    .take_while(|line| !line.is_empty())
                    .collect();
                let authorized = headers
                    .iter()
                    .map(|line| line.to_ascii_lowercase())
                    .any(|line| {
                        line == "authorization: bearer xoxb-test"
                            || line == "authorization: bearer xoxp-test"
                    });
                let length = headers.iter().find_map(|line| {
                    let (name, value) = line.split_once(": ")?;
                    name.eq_ignore_ascii_case("content-length")
                        .then(|| value.parse().unwrap())
                });
                let mut body = vec![0; length.unwrap_or(0)];
                reader.read_exact(&mut body).unwrap();
                let target = request.trim_end_matches(" HTTP/1.1").to_string();
                if target.starts_with("POST") {
                    let body: Value = serde_json::from_slice(&body).unwrap();
                    let words = body["text"].as_str().unwrap().to_string();
                    posts.lock().unwrap().push(body);
                    if words.contains("끊김") {
                        continue; // Closes the connection without an answer.
                    }
                }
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
        Self {
            url,
            requests,
            posted,
        }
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
        return ok(
            json!({"ok": true, "team": "테스트 팀", "team_id": "T1", "user": "han", "user_id": "USELF", "bot_id": "BSELF", "url": "https://example.slack.com/"}),
        );
    }
    if has("/chat.postMessage") {
        return ok(json!({"ok": true, "ts": "9.000001"}));
    }
    if has("/conversations.members") {
        return ok(json!({"ok": true, "members": ["U1", "UBOT", "USELF"]}));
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
            json!({"name": "han", "profile": {"display_name": "한 <석>", "image_72": "https://avatars.slack-edge.com/han.png"}})
        } else if has("user=UBOT") {
            json!({"name": "muse", "is_bot": true, "profile": {"real_name": "Muse 봇", "image_72": "https://elsewhere.example.com/muse.png"}})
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
                "text": "요약", "reply_count": 2, "reply_users": ["U1", "UBOT"], "latest_reply": "6.000000", "blocks": [
                    {"type": "header", "text": {"type": "plain_text", "text": "보고"}},
                    {"type": "section", "text": {"type": "mrkdwn", "text": "<@U1> 확인"}}]},
            {"ts": "2.000000", "user": "U1", "text": "<@UBOT> &lt;안녕&gt; <@UGONE>",
                "blocks": [{"type": "rich_text"}], "files": [{"name": "표.png"}]}
        ]}));
    }
    if has("/conversations.replies") && has("ts=9.000001") {
        return ok(json!({"ok": true, "messages": [
            {"ts": "9.000001", "user": "U1", "text": "부탁"},
            {"ts": "9.100000", "user": "U1", "text": "내가 덧붙인 말"},
            {"ts": "9.200000", "user": "UBOT", "text": "찾았습니다"},
            {"ts": "9.300000", "user": "UBOT", "text": "표는 이렇습니다"}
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
            {"ts": "2.000000", "author": "한 <석>", "photo": "https://avatars.slack-edge.com/han.png", "via": null, "replies": 0, "link": link("2"),
                "text": "<@UBOT|Muse 봇> &lt;안녕&gt; <@UGONE|UGONE>", "files": ["표.png"]},
            {"ts": "3.000000", "author": "Muse 봇", "photo": null, "via": null, "replies": 2, "link": link("3"),
                "text": "보고\n<@U1|한 &lt;석&gt;> 확인", "files": []},
            {"ts": "4.000000", "author": "한 <석>", "photo": "https://avatars.slack-edge.com/han.png", "via": "Muse", "replies": 0, "link": link("4"),
                "text": "내 이름으로 올린 글", "files": []},
            {"ts": "5.000000", "author": "알림", "photo": null, "via": null, "replies": 0, "link": link("5"),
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
        ..Settings::default()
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

#[test]
fn finds_the_bots_of_a_channel_and_when_they_last_wrote() {
    let mut client = FakeSlack::start(READ_ONLY).connect();
    let posters = json_of(client.posters("C1").unwrap());
    // Muse posts under a person's name, so only its app can tell it apart.
    let expected = json!([{"id": "UBOT", "name": "Muse 봇"}, {"id": "B1", "name": "Muse"}]);
    assert_eq!(posters, expected);

    let last = client.last_written("C1").unwrap();
    assert_eq!(last["UBOT"], "6.000000", "an answer in a thread counts");
    assert_eq!(last["B1"], "4.000000");
}

const WRITE: &str = "identify,chat:write";

#[test]
fn a_sending_token_can_do_nothing_else() {
    let refuse = |scopes, token| {
        let slack = FakeSlack::start(scopes);
        Sender::connect_to(&slack.url, token).err().unwrap()
    };
    let reads = "identify,chat:write,channels:history";
    assert!(refuse(reads, "xoxp-test").contains("channels:history"));
    assert!(refuse("identify", "xoxp-test").contains("chat:write"));
    assert!(refuse(WRITE, "xoxb-test").contains("xoxp-"));
}

/// A window with one added agent, whose messages go to a stand-in for Slack.
struct Window {
    home: PathBuf,
    settings: Settings,
    slack: FakeSlack,
    store: Arc<Store>,
    post: Post,
    broken: Arc<Mutex<Option<String>>>,
}

impl Window {
    fn new(name: &str) -> Self {
        let home = std::env::temp_dir().join(format!("dw-send-{name}-{}", std::process::id()));
        let dirs = SpaceDirs::new(&home, Space::Personal);
        let settings = Settings {
            enabled: true,
            team: Some("팀".into()),
            team_id: Some("T1".into()),
            channels: vec![SlackChannel {
                id: "C1".into(),
                name: "agents".into(),
            }],
            agents: vec![ChannelAgent {
                id: "UBOT".into(),
                name: "Pickle".into(),
                channel: "C1".into(),
                automatic: false,
                good_at: String::new(),
            }],
            sender: Some("han".into()),
        };
        settings.save(&dirs.settings).unwrap();
        let slack = FakeSlack::start(WRITE);
        let store = Arc::new(Store::open(&dirs).unwrap());
        let broken = Arc::new(Mutex::new(None));
        let (url, problem) = (slack.url.clone(), broken.clone());
        let post = Post::new(
            store.clone(),
            dirs.settings,
            move || Sender::connect_to(&url, "xoxp-test"),
            move |_| problem.lock().unwrap().clone(),
        )
        .unwrap();
        Self {
            home,
            settings,
            slack,
            store,
            post,
            broken,
        }
    }

    fn allow(&mut self, automatic: bool) {
        self.settings.agents[0].automatic = automatic;
        let folder = SpaceDirs::new(&self.home, Space::Personal).settings;
        self.settings.save(&folder).unwrap();
    }

    /// The secretary answers the user with a message to `agent`. Returns it after the app looked.
    fn written(&self, id: &str, agent: &str, text: &str) -> Send {
        let turn = |id: &str, from, state| Turn {
            id: id.into(),
            from,
            text: "말".into(),
            at: 1,
            state,
            error: None,
            task: None,
            side: None,
            adopted: None,
            files: vec![],
            by: None,
        };
        let (said, answer) = (format!("u{id}"), format!("a{id}"));
        let user = turn(&said, From::User, TurnState::Waiting);
        self.store.say(&said, user).unwrap();
        let send = Send {
            id: id.into(),
            author: From::Secretary,
            turn: Some(answer.clone()),
            replaces: None,
            channel: "C1".into(),
            channel_name: "agents".into(),
            agent: agent.into(),
            agent_name: "Pickle".into(),
            text: text.into(),
            at: 1,
            state: SendState::New,
            automatic: false,
            reason: None,
            link: None,
        };
        let answer = turn(&answer, From::Secretary, TurnState::Done);
        self.store.reply(&said, &answer, None, &[send]).unwrap();
        self.post.look_at_new().unwrap();
        self.store.send(id).unwrap()
    }

    fn posted(&self) -> usize {
        self.slack.posted.lock().unwrap().len()
    }
}

impl Drop for Window {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.home);
    }
}

#[test]
fn the_secretary_s_message_waits_for_the_user_and_goes_out_once() {
    let window = Window::new("wait");
    let send = window.written("s1", "UBOT", "<!channel> A & B");
    assert_eq!((send.state, window.posted()), (SendState::Feedback, 0));

    let sent = window
        .post
        .decide("s1", Decision::Send, &send.text)
        .unwrap();
    assert_eq!((sent.state, sent.automatic), (SendState::Sent, false));
    let link = "https://example.slack.com/archives/C1/p9000001";
    assert_eq!(sent.link.as_deref(), Some(link));
    let posted = window.slack.posted.lock().unwrap()[0].clone();
    assert_eq!(posted["channel"], "C1");
    // Nobody but the recipient is called.
    assert_eq!(posted["text"], "<@UBOT> &lt;!channel&gt; A &amp; B");

    for decision in [Decision::Send, Decision::Drop] {
        assert!(window.post.decide("s1", decision, &send.text).is_err());
    }
    assert_eq!(window.posted(), 1);

    let events = window.store.events(&Span::default()).unwrap();
    let states: Vec<_> = events
        .iter()
        .filter(|event| event.kind.starts_with("send."))
        .map(|event| event.body["state"].as_str().unwrap())
        .collect();
    assert_eq!(states, ["new", "feedback", "sending", "sent"]);
}

#[test]
fn changed_words_are_a_new_message_and_the_old_ones_stay() {
    let window = Window::new("edit");
    window.written("s1", "UBOT", "처음");
    let sent = window.post.decide("s1", Decision::Send, "고침").unwrap();
    assert_eq!((sent.state, sent.author), (SendState::Sent, From::User));
    assert_eq!(sent.replaces.as_deref(), Some("s1"));
    let old = window.store.send("s1").unwrap();
    assert_eq!((old.state, &*old.text), (SendState::Dropped, "처음"));

    window.written("s2", "UBOT", "그만");
    window.post.decide("s2", Decision::Drop, "").unwrap();
    assert!(window.post.decide("s2", Decision::Send, "그만").is_err());
    assert_eq!(window.posted(), 1);
}

#[test]
fn a_rule_covers_its_recipient_only_and_until_it_is_taken_back() {
    let mut window = Window::new("rule");
    window.allow(true);
    let send = window.written("s1", "UBOT", "하나");
    assert_eq!((send.state, send.automatic), (SendState::Sent, true));
    // Somebody else in the same channel.
    assert_eq!(
        window.written("s2", "UOTHER", "둘").state,
        SendState::Feedback
    );
    let secret = window.written("s3", "UBOT", "xoxb-1234567890-abcdefghij");
    assert_eq!(secret.state, SendState::Feedback);
    assert!(secret.reason.unwrap().contains("토큰"));

    window.allow(false);
    assert_eq!(
        window.written("s4", "UBOT", "넷").state,
        SendState::Feedback
    );
    assert_eq!(window.posted(), 1);
}

#[test]
fn after_five_in_a_row_the_user_decides_again() {
    let mut window = Window::new("row");
    window.allow(true);
    for index in 0..5 {
        let send = window.written(&format!("s{index}"), "UBOT", "글");
        assert_eq!(send.state, SendState::Sent);
    }
    let held = window.written("s5", "UBOT", "글");
    assert_eq!(held.state, SendState::Feedback);
    assert!(held.reason.unwrap().contains("5번"));
    window.post.decide("s5", Decision::Send, "글").unwrap();
    assert_eq!(window.written("s6", "UBOT", "글").state, SendState::Sent);
}

#[test]
fn a_lost_answer_is_not_sent_again_by_itself() {
    let window = Window::new("lost");
    let send = window.post.send("r1", "C1", "UBOT", "끊김").unwrap();
    assert_eq!(send.state, SendState::Unknown);
    window.post.send("r1", "C1", "UBOT", "끊김").unwrap();
    window.post.look_at_new().unwrap();
    assert_eq!(window.posted(), 1);

    let again = window
        .post
        .decide(&send.id, Decision::Send, "다시")
        .unwrap();
    assert_eq!(again.state, SendState::Sent);
}

#[test]
fn what_was_being_sent_when_the_app_closed_is_unknown() {
    let window = Window::new("closed");
    window.written("s1", "UBOT", "글");
    let sending = Step::to(SendState::Sending);
    let from = [SendState::Feedback];
    window.store.step_send("s1", &from, &sending).unwrap();
    let never = || Err::<Sender, _>("부르면 안 됩니다".to_string());
    Post::new(window.store.clone(), window.home.clone(), never, |_| None).unwrap();
    assert_eq!(window.store.send("s1").unwrap().state, SendState::Unknown);
}

#[test]
fn nothing_is_sent_to_a_lost_channel_or_to_somebody_not_added() {
    let mut window = Window::new("broken");
    window.allow(true);
    *window.broken.lock().unwrap() = Some("이유".into());
    let error = window.post.send("r1", "C1", "UBOT", "글").unwrap_err();
    assert!(error.contains("끊겨") && error.contains("이유"), "{error}");
    assert!(window.store.sends().unwrap().is_empty());
    assert_eq!(
        window.written("s1", "UBOT", "글").state,
        SendState::Feedback
    );
    assert!(window.post.decide("s1", Decision::Send, "글").is_err());
    assert_eq!(window.store.send("s1").unwrap().state, SendState::Feedback);

    *window.broken.lock().unwrap() = None;
    assert!(window.post.send("r2", "C1", "UOTHER", "글").is_err());
    assert!(window.post.send("r3", "C2", "UBOT", "글").is_err());
    assert_eq!(window.posted(), 0);
}

#[test]
fn the_watch_tells_a_lost_connection_from_a_lost_channel() {
    let mut settings = Settings {
        enabled: true,
        team: Some("팀".into()),
        ..Settings::default()
    };
    for (channel, id) in [("C1", "B1"), ("BUSY", "UBOT")] {
        settings.set_agent(ChannelAgent {
            id: id.into(),
            name: id.into(),
            channel: channel.into(),
            automatic: false,
            good_at: String::new(),
        });
    }
    let watch = Watch::default();
    watch.reset(&settings);
    assert_eq!(watch.status().connection, Connection::Checking);
    assert!(watch.problem("C1").is_some(), "not looked yet");

    let mut client = FakeSlack::start(READ_ONLY).connect();
    assert!(watch.look(&settings, Ok(&mut client)));
    assert_eq!(watch.problem("C1"), None);
    assert!(watch.problem("BUSY").unwrap().contains("한도"));
    assert_eq!(watch.status().channels["C1"].last["B1"], "4.000000");

    assert!(!watch.look(&settings, Err("끊김".into())));
    assert_eq!(watch.status().connection, Connection::Lost);
    assert_eq!(watch.problem("C1").as_deref(), Some("끊김"));
    // The times are still true.
    assert_eq!(watch.status().channels["C1"].last["B1"], "4.000000");
}

#[test]
fn an_agents_answer_below_the_secretarys_message_is_found_once_it_is_whole() {
    let window = Window::new("answers");
    let reader = FakeSlack::start(READ_ONLY);
    let mut client = reader.connect();
    let mut answers = Answers::default();
    let start = Instant::now();
    let mut look = |after: u64, at: u64, settings: &Settings| {
        let (sends, known) = (window.store.sends(), window.store.answers());
        let now = start + Duration::from_secs(after);
        answers.look(
            &mut client,
            settings,
            &sends.unwrap(),
            &known.unwrap(),
            at,
            now,
        )
    };
    // What the user wrote without the secretary is not for the secretary.
    window.post.send("r1", "C1", "UBOT", "직접").unwrap();
    window.written("s1", "UBOT", "찾아 줘");
    let settings = &window.settings;
    assert_eq!(look(0, 2, settings), []);
    assert_eq!(reader.count("/conversations.replies"), 0, "nothing is sent");

    // The user changed the words, and it is still the secretary's.
    let sent = window.post.decide("s1", Decision::Send, "꼭 찾아 줘");
    let sent = sent.unwrap();
    let at = sent.at;
    assert_eq!(look(0, at, settings), [], "the agent may still be writing");
    assert_eq!(look(30, at, settings), []);
    let found = look(60, at, settings);
    assert_eq!(found.len(), 1);
    assert_eq!(found[0].send, sent.id);
    assert_eq!(found[0].text, "찾았습니다\n\n표는 이렇습니다");

    let answer = ChannelAnswer {
        id: "a1".into(),
        send: sent.id.clone(),
        ts: found[0].ts.clone(),
        text: found[0].text.clone(),
        at,
        state: TurnState::Waiting,
        error: None,
        report: None,
        by: None,
    };
    window.store.add_answer(&answer).unwrap();
    for after in [90, 300] {
        assert_eq!(look(after, at, settings), [], "it is read once");
    }
    let looks = reader.count("/conversations.replies");
    look(600, at + 24 * 60 * 60 * 1000, settings);
    look(600, at, &Settings::default());
    assert_eq!(reader.count("/conversations.replies"), looks);

    let by = Choice::default_of(Agent::Claude);
    window.store.report("a1", "찾았답니다", &by, &[]).unwrap();
    let kept = window.store.answers().unwrap().remove(0);
    assert_eq!(kept.report.as_deref(), Some("찾았답니다"));
    assert_eq!((kept.state, kept.by), (TurnState::Done, Some(by)));
    let failed = window.store.set_answer("a1", TurnState::Failed, None);
    assert!(failed.is_err(), "a report stays");
}
