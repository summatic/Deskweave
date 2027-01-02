//! Reads and sends with a stand-in for the device, which shows what KakaoTalk 26.11.1 showed on a
//! real one, with made-up rooms.

use std::path::PathBuf;
use std::sync::{Arc, Mutex};

use deskweave_lib::contacts;
use deskweave_lib::desk::{From, Records, Turn, TurnState};
use deskweave_lib::device::sdk::closed_to_agents;
use deskweave_lib::kakao::{Element, Heard, Phone, Service, Settings, CHANNEL};
use deskweave_lib::records::{Send, SendState, Store};
use deskweave_lib::secretary::{Handed, Message, Reply};
use deskweave_lib::slack::{self, ChannelAgent, Decision};
use deskweave_lib::space::{Space, SpaceDirs};
use serde_json::{json, Value};

/// What the device does wrong.
#[derive(Clone, Copy, Default, PartialEq)]
enum Fault {
    #[default]
    None,
    OtherRoomOpens,
    TextChanges,
    /// The press works, but its answer does not come.
    PressBreaks,
    PressDoesNothing,
    OtherApp,
}

#[derive(Default)]
struct Device {
    /// Name, last message, unread.
    rooms: Vec<(String, String, String)>,
    open: Option<String>,
    said: Vec<String>,
    input: String,
    /// Going back puts it away first, and leaves the room open.
    keyboard: bool,
    left_kakao: bool,
    fault: Fault,
    /// Room, text, number.
    notices: Vec<(String, String, i64)>,
    presses: usize,
    opened: usize,
}

#[derive(Clone, Default)]
struct Fake(Arc<Mutex<Device>>);

fn element(id: &str, text: &str, y: usize, children: Vec<Value>) -> Value {
    json!({"identifier": format!("com.kakao.talk:id/{id}"), "text": text, "children": children,
        "rect": {"x": 0, "y": y, "width": 100, "height": 50}})
}

const INPUT: usize = 5000;
const BUTTON: usize = 6000;

impl Fake {
    fn with(rooms: &[(&str, &str)]) -> Self {
        let fake = Self::default();
        let rooms = rooms
            .iter()
            .map(|(name, last)| (name.to_string(), last.to_string(), String::new()));
        fake.0.lock().unwrap().rooms = rooms.collect();
        fake
    }

    fn device<T>(&self, change: impl FnOnce(&mut Device) -> T) -> T {
        change(&mut self.0.lock().unwrap())
    }
}

impl Phone for Fake {
    fn open(&mut self) -> Result<(), String> {
        Ok(())
    }

    fn screen(&mut self) -> Result<Element, String> {
        let device = self.0.lock().unwrap();
        if device.fault == Fault::OtherApp {
            return Ok(Element::default());
        }
        let rows = device.rooms.iter().enumerate();
        let rows = rows.map(|(index, (name, last, unread))| {
            let mut parts = vec![
                element("name", name, 0, vec![]),
                json!({"identifier": "com.kakao.talk:id/message", "label": last}),
                element("time", "3:20 PM", 0, vec![]),
            ];
            if !unread.is_empty() {
                parts.push(element("unread_count", unread, 0, vec![]));
            }
            json!({"rect": {"x": 0, "y": index * 100, "width": 100, "height": 50},
                "children": [element("layout_content", "", 0, parts)]})
        });
        let mut shown = vec![element("recycler_view", "", 0, rows.collect())];
        if let Some(room) = &device.open {
            let bubbles = device.said.iter().map(|text| {
                let message = element("message", text, 0, vec![]);
                let parts = vec![message, element("chat_info", "3:20", 0, vec![])];
                element("bubble_root", "", 0, parts)
            });
            // An empty field shows its hint.
            let input = match device.input.as_str() {
                "" => "Message",
                text => text,
            };
            let mut parts = vec![
                element("toolbar_default_title_text", room, 0, vec![]),
                element("chat_log_recycler_list", "", 0, bubbles.collect()),
                element("message_edit_text", input, INPUT, vec![]),
            ];
            if !device.input.is_empty() {
                parts.push(element("send_button_layout", "Send", BUTTON, vec![]));
            }
            shown.push(element("chat_room_root", "", 0, parts));
        }
        Ok(serde_json::from_value(json!({ "children": shown })).unwrap())
    }

    fn tap(&mut self, _: i64, y: i64) -> Result<(), String> {
        let mut device = self.0.lock().unwrap();
        match y as usize {
            y if y >= BUTTON => {
                device.presses += 1;
                if device.fault != Fault::PressDoesNothing {
                    let text = std::mem::take(&mut device.input);
                    device.said.push(text);
                }
                if device.fault == Fault::PressBreaks {
                    return Err("끊김".into());
                }
            }
            y if y >= INPUT => device.keyboard = true,
            y => {
                device.opened += 1;
                let index = match device.fault {
                    Fault::OtherRoomOpens => 1,
                    _ => y / 100,
                };
                device.open = Some(device.rooms[index].0.clone());
            }
        }
        Ok(())
    }

    fn fill(&mut self, text: &str) -> Result<(), String> {
        let mut device = self.0.lock().unwrap();
        device.input = match device.fault {
            Fault::TextChanges if !text.is_empty() => format!("{text}!"),
            _ => text.to_string(),
        };
        Ok(())
    }

    fn back(&mut self) -> Result<(), String> {
        let mut device = self.0.lock().unwrap();
        if std::mem::take(&mut device.keyboard) {
            return Ok(());
        }
        device.left_kakao |= device.open.take().is_none();
        Ok(())
    }

    fn notices(&mut self) -> Result<Vec<String>, String> {
        let shown = |(room, text, log): &(String, String, i64)| {
            format!(
                "NotificationRecord(0x0: pkg=com.kakao.talk user=UserHandle{{0}})
      extras={{
          android.title=String ({room})
          android.text=String ({text})
          android.bigText=null
          chatLogId=Long ({log})
          android.isGroupConversation=Boolean (false)
      }}"
            )
        };
        Ok(self.device(|it| it.notices.iter().map(shown).collect()))
    }

    fn rest(&mut self) {}
}

struct Setup {
    home: PathBuf,
    folder: PathBuf,
    store: Arc<Store>,
    service: Service,
    fake: Fake,
}

impl Drop for Setup {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.home);
    }
}

/// With "가족" picked and seen.
fn setup(name: &str, rooms: &[(&str, &str)]) -> Setup {
    let home = std::env::temp_dir().join(format!("deskweave-kakao-{name}-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&home);
    let dirs = SpaceDirs::new(&home, Space::Personal);
    std::fs::create_dir_all(&dirs.records).unwrap();
    let store = Arc::new(Store::open(&dirs).unwrap());
    let fake = Fake::with(rooms);
    let phone = fake.clone();
    let service = Service::new(dirs.settings.clone(), store.clone(), move || {
        Ok(Box::new(phone.clone()))
    });
    service.enable(true).unwrap();
    service.look().unwrap();
    service.set_room("가족", true).unwrap();
    service.look().unwrap();
    Setup {
        home,
        folder: dirs.settings,
        store,
        service,
        fake,
    }
}

impl Setup {
    /// What the secretary would get.
    fn heard(&self, words: &str) -> Vec<Heard> {
        let rooms = contacts::load(&self.folder).rooms();
        self.store.heard(&rooms, words).unwrap()
    }

    /// As after the app was closed.
    fn reopened(&self) -> Service {
        let phone = self.fake.clone();
        let connect = move || Ok(Box::new(phone.clone()) as Box<dyn Phone>);
        Service::new(self.folder.clone(), self.store.clone(), connect)
    }

    /// A message from the secretary, written after reading the rooms.
    fn waiting(&self, text: &str) -> Send {
        let count = self.store.sends().unwrap().len();
        let turn = |id: String, from, state| Turn {
            id,
            from,
            text: "카톡 답장 써 줘".into(),
            at: 1,
            state,
            error: None,
            task: None,
            by: None,
            side: None,
            adopted: None,
            files: vec![],
        };
        let asked = turn(format!("c{count}"), From::User, TurnState::Waiting);
        self.store.say(&format!("r{count}"), asked.clone()).unwrap();
        let answer = turn(format!("a{count}"), From::Secretary, TurnState::Done);
        let message = Message {
            to: format!("{CHANNEL}/가족"),
            text: text.into(),
            why: None,
        };
        let contacts = contacts::load(&self.folder);
        let id = format!("s{count}");
        let send = message.send(id, &contacts, &answer, "", true).unwrap();
        let sends = [send.clone()];
        self.store.reply(&asked.id, &answer, None, &sends).unwrap();
        assert_eq!(send.state, SendState::Feedback);
        send
    }

    fn approve(&self, text: &str) -> Send {
        let send = self.waiting(text);
        self.service.decide(&send.id, Decision::Send, text).unwrap()
    }
}

#[test]
fn all_rooms_are_heard_as_they_come_but_not_those_left_out() {
    let setup = setup(
        "all",
        &[
            ("가족", "저녁?"),
            ("모임", "내일"),
            ("같은", "1"),
            ("같은", "2"),
        ],
    );
    let rooms = || -> Vec<String> {
        let heard = setup.heard("");
        let reachable = contacts::load(&setup.folder).reachable();
        assert_eq!(heard.len(), reachable.len());
        heard.into_iter().map(|it| it.room).collect()
    };
    setup.service.set_all(true).unwrap();
    setup.service.look().unwrap();
    assert_eq!(rooms(), ["가족", "모임"]);

    setup.service.set_room("모임", false).unwrap();
    let new = ("새 방".to_string(), "안녕".to_string(), "1".to_string());
    setup.fake.device(|device| device.rooms.insert(0, new));
    setup.service.look().unwrap();
    assert_eq!(rooms(), ["가족", "새 방"]);

    // Also when it is out of view.
    setup
        .fake
        .device(|device| device.rooms.retain(|it| it.0 != "모임"));
    setup.service.look().unwrap();
    setup.service.set_room("모임", true).unwrap();
    assert_eq!(contacts::load(&setup.folder).reachable().len(), 3);

    setup.service.set_all(false).unwrap();
    setup.service.look().unwrap();
    assert_eq!(rooms(), ["가족"]);
    assert_eq!(setup.fake.device(|device| device.opened), 0);
}

#[test]
fn only_picked_rooms_are_heard_and_none_is_opened() {
    let setup = setup("heard", &[("가족", "저녁?"), ("비밀", "몰래")]);
    let heard = || {
        let heard = setup.heard("");
        assert_eq!(heard.len(), 1);
        assert_eq!(heard[0].room, "가족");
        let messages = heard[0].messages.iter().map(|it| it.text.clone());
        messages.collect::<Vec<_>>()
    };
    assert_eq!(heard(), ["저녁?"]);
    setup.service.look().unwrap();
    assert_eq!(heard(), ["저녁?"], "the same message counts once");
    setup.fake.device(|it| it.rooms[0].2 = "1".into());
    setup.service.look().unwrap();
    assert_eq!(heard(), ["저녁?", "저녁?"], "the same words again");
    setup.fake.device(|it| it.rooms[0].1 = "7시".into());
    setup.service.look().unwrap();
    assert_eq!(heard(), ["저녁?", "저녁?", "7시"]);
    assert_eq!(setup.fake.device(|it| it.opened), 0);

    assert!(setup.service.read("비밀").is_err());
    setup
        .fake
        .device(|it| it.said = vec!["첫 줄".into(), "둘째".into()]);
    setup.service.read("가족").unwrap();
    assert_eq!(heard()[3..], ["첫 줄", "둘째"]);
    assert_eq!(setup.fake.device(|it| it.open.clone()), None);

    setup.service.set_room("가족", false).unwrap();
    assert!(setup.heard("").is_empty());
    assert!(setup.service.set_room("없는 방", true).is_err());
}

#[test]
fn what_was_read_stays_until_the_user_deletes_it() {
    let setup = setup("kept", &[("가족", "저녁?"), ("비밀", "몰래")]);
    let texts = |words: &str| -> Vec<String> {
        let messages = setup.heard(words).into_iter().flat_map(|it| it.messages);
        messages.map(|it| it.text).collect()
    };
    let service = setup.reopened();
    service.look().unwrap();
    assert_eq!(texts(""), ["저녁?"], "the same message after a start");

    // What the list missed comes in at its place, and nothing twice.
    setup.fake.device(|it| {
        it.rooms[0].1 = "사진을 보냈습니다.".into();
        it.said = ["안녕", "저녁?", "좋아", "[사진]"]
            .map(String::from)
            .to_vec();
    });
    service.look().unwrap();
    service.read("가족").unwrap();
    let all = ["사진을 보냈습니다.", "안녕", "저녁?", "좋아", "[사진]"];
    assert_eq!(texts(""), all);
    service.read("가족").unwrap();
    assert_eq!(texts(""), all);
    assert!(setup.heard("")[0].messages[0].seen.ends_with("(오늘)"));

    // Old messages are found by a word.
    for index in 0..400 {
        let text = format!("글 {index}");
        setup.store.add_to_room("가족", &text, "").unwrap();
    }
    assert!(!texts("").contains(&"좋아".to_string()));
    assert!(texts("좋아는 언제였지").contains(&"좋아".to_string()));

    setup.service.set_room("가족", false).unwrap();
    assert!(texts("좋아").is_empty());
    setup.service.set_room("가족", true).unwrap();
    assert!(!texts("").is_empty());
    service.forget().unwrap();
    assert!(texts("좋아").is_empty());
    let files = std::fs::read_dir(SpaceDirs::new(&setup.home, Space::Personal).records).unwrap();
    for file in files {
        let bytes = std::fs::read(file.unwrap().path()).unwrap();
        let word = "글 399".as_bytes();
        assert!(
            !bytes.windows(word.len()).any(|it| it == word),
            "still in the file"
        );
    }
}

#[test]
fn every_notification_is_kept_once() {
    let setup = setup("notices", &[("가족", "저녁?"), ("비밀", "몰래")]);
    let texts = |room: &str| -> Vec<String> {
        let heard = setup.store.heard(&[room.to_string()], "").unwrap();
        let messages = heard.into_iter().flat_map(|it| it.messages);
        messages.map(|it| it.text).collect()
    };
    let notify = |room: &str, text: &str, log| {
        let notice = (room.to_string(), text.to_string(), log);
        setup.fake.device(|it| {
            it.notices.retain(|it| it.0 != room);
            it.notices.push(notice);
        });
    };
    let list = |last: &str, unread: &str| {
        setup.fake.device(|it| {
            it.rooms[0].1 = last.into();
            it.rooms[0].2 = unread.into();
        });
        setup.service.look().unwrap();
    };
    let notices = || setup.service.look_at_notices().unwrap();

    // The list shows only the last of them.
    notify("가족", "7시", 1);
    notices();
    notices();
    // Who wrote what only the list showed is not known: it may be the user.
    let shown = serde_json::to_value(setup.service.view().unwrap()).unwrap();
    let messages = shown["heard"][0]["messages"].as_array().unwrap();
    let written: Vec<_> = messages.iter().map(|it| (&it["by"], &it["text"])).collect();
    assert_eq!(json!(written), json!([[null, "저녁?"], ["가족", "7시"]]));
    notify("가족", "아니 8시", 2);
    notices();
    list("아니 8시", "2");
    list("아니 8시", "2");
    let mut all = vec!["저녁?", "7시", "아니 8시"];
    assert_eq!(texts("가족"), all);

    // The same words again, and other words in the list.
    notify("가족", "아니 8시", 3);
    list("아니 8시", "3");
    notify("가족", "사진을 보냈습니다.", 4);
    list("사진", "4");
    list("사진", "4");
    all.extend(["아니 8시", "사진을 보냈습니다."]);
    assert_eq!(texts("가족"), all);

    // The list was quicker.
    setup.fake.device(|it| it.notices.clear());
    list("응", "5");
    notify("가족", "응", 5);
    list("응", "5");
    all.push("응");
    assert_eq!(texts("가족"), all);

    // What stands in the room does not make a notification new.
    setup
        .fake
        .device(|it| it.said = vec!["아니 8시".into(), "[사진]".into(), "응".into()]);
    setup.service.read("가족").unwrap();
    let count = texts("가족").len();
    setup.reopened().look().unwrap();
    assert_eq!(texts("가족").len(), count);

    // A room that is neither picked nor in view is kept, but not for agents.
    notify("먼 방", "안녕", 6);
    notices();
    assert_eq!(texts("먼 방"), ["안녕"]);
    assert!(setup.heard("").iter().all(|it| it.room == "가족"));
    setup.service.set_all(true).unwrap();
    notices();
    assert!(setup.heard("").iter().any(|it| it.room == "먼 방"));
    setup.service.set_room("먼 방", false).unwrap();
    notify("먼 방", "또 안녕", 7);
    notices();
    assert_eq!(texts("먼 방"), ["안녕"]);

    // Also while the list is not on the screen.
    setup.fake.device(|it| it.fault = Fault::OtherApp);
    notify("가족", "어디?", 8);
    setup.service.look().unwrap();
    assert_eq!(texts("가족").last().unwrap(), "어디?");
    assert_eq!(setup.fake.device(|it| (it.opened, it.presses)), (1, 0));
}

#[test]
fn an_approved_message_is_sent_once() {
    let setup = setup("sent", &[("가족", "저녁?"), ("비밀", "몰래")]);
    let send = setup.waiting("7시에 갈게\n먼저 먹어");
    setup.service.look().unwrap();
    assert_eq!(setup.fake.device(|it| it.presses), 0);
    let sent = setup.service.decide(&send.id, Decision::Send, &send.text);
    assert_eq!(sent.unwrap().state, SendState::Sent);
    let again = setup.service.decide(&send.id, Decision::Send, &send.text);
    assert!(again.is_err());
    setup.fake.device(|it| {
        assert_eq!((it.presses, it.said.len()), (1, 1));
        assert_eq!(it.open, None, "an open room would mark messages as read");
        assert!(!it.left_kakao);
    });

    // Changed words are the ones that go out.
    let send = setup.waiting("초안");
    let sent = setup.service.decide(&send.id, Decision::Send, "고친 글");
    assert_eq!(sent.unwrap().replaces, Some(send.id));
    assert_eq!(setup.fake.device(|it| it.said[1].clone()), "고친 글");

    let send = setup.waiting("안 보낼 글");
    let dropped = setup.service.decide(&send.id, Decision::Drop, "");
    assert_eq!(dropped.unwrap().state, SendState::Dropped);
    assert_eq!(setup.fake.device(|it| it.presses), 2);
}

#[test]
fn nothing_is_pressed_when_something_looks_wrong() {
    let setup = setup("wrong", &[("가족", "저녁?"), ("비밀", "몰래")]);
    let refused = |why: &str| {
        let send = setup.approve("갈게");
        assert_eq!(send.state, SendState::Failed, "{why}");
        setup.fake.device(|it| {
            assert_eq!(it.presses, 0, "{why}");
            assert!(it.fault == Fault::OtherApp || it.open.is_none(), "{why}");
            assert!(!it.left_kakao, "{why}");
        });
    };
    for fault in [Fault::OtherRoomOpens, Fault::TextChanges, Fault::OtherApp] {
        setup.fake.device(|it| it.fault = fault);
        refused("fault");
        assert_eq!(setup.fake.device(|it| std::mem::take(&mut it.input)), "");
    }
    setup.fake.device(|it| it.fault = Fault::None);

    setup.fake.device(|it| it.input = "쓰던 글".into());
    refused("the user was writing");
    let kept = setup.fake.device(|it| std::mem::take(&mut it.input));
    assert_eq!(kept, "쓰던 글");

    setup.fake.device(|it| it.rooms[1].0 = "가족".into());
    refused("two rooms have the name");
    setup.fake.device(|it| it.rooms.clear());
    refused("the room is not in view");

    // Taken back while the message waited.
    let send = setup.waiting("갈게");
    setup.service.set_room("가족", false).unwrap();
    assert!(setup
        .service
        .decide(&send.id, Decision::Send, "갈게")
        .is_err());
    assert_eq!(setup.fake.device(|it| it.presses), 0);
}

#[test]
fn an_unclear_press_is_not_repeated() {
    let setup = setup("unclear", &[("가족", "저녁?")]);
    for (index, fault) in [Fault::PressBreaks, Fault::PressDoesNothing]
        .into_iter()
        .enumerate()
    {
        setup.fake.device(|it| {
            it.fault = fault;
            it.input.clear();
        });
        assert_eq!(setup.approve("갈게").state, SendState::Unknown);
        setup.service.look().unwrap();
        assert_eq!(setup.fake.device(|it| it.presses), index + 1);
    }
}

#[test]
fn what_others_wrote_starts_nothing() {
    let setup = setup("others", &[("가족", "저녁?")]);
    let contacts = contacts::load(&setup.folder);
    assert!(contacts.asks_about_rooms("카톡 온 거 있어?"));
    assert!(contacts.asks_about_rooms("가족 방에 뭐래?"));
    assert!(!contacts.asks_about_rooms("이 버그 고쳐 줘"));

    let mut reply = Reply {
        reply: "맡겼습니다.".into(),
        task: Some(Handed {
            files: vec![],
            title: "일".into(),
            brief: String::new(),
            constraints: vec![],
            exclusions: vec![],
            folder: None,
        }),
        messages: vec![],
    };
    reply.leave_it_to_the_user();
    assert!(reply.task.is_none() && reply.reply.contains("직접"));

    // Not even to somebody who gets messages without approval.
    let mut slack = slack::Settings {
        enabled: true,
        ..slack::Settings::default()
    };
    slack.set_agent(ChannelAgent {
        id: "U1".into(),
        name: "Pickle".into(),
        channel: "C1".into(),
        automatic: true,
        good_at: String::new(),
    });
    let contacts = contacts::contacts(&slack, &Settings::load(&setup.folder).unwrap());
    let message = Message {
        to: "C1/U1".into(),
        text: "가족 방 이야기".into(),
        why: None,
    };
    let answer = Turn {
        id: "a".into(),
        from: From::Secretary,
        text: String::new(),
        at: 1,
        state: TurnState::Done,
        error: None,
        task: None,
        by: None,
        side: None,
        adopted: None,
        files: vec![],
    };
    let state = |heard| {
        let send = message
            .clone()
            .send("s".into(), &contacts, &answer, "", heard);
        send.unwrap().state
    };
    assert_eq!(state(true), SendState::Feedback);
    assert_eq!(state(false), SendState::New);

    Settings::default().save(&setup.folder).unwrap();
    assert!(contacts::load(&setup.folder).reachable().is_empty());
}

#[test]
fn the_device_is_closed_to_agents_once_it_exists() {
    let home = std::env::temp_dir().join(format!("deskweave-kakao-avd-{}", std::process::id()));
    assert!(closed_to_agents(&home).ports.is_empty());
    let disk = home.join(".android/avd/deskweave-kakao.avd");
    std::fs::create_dir_all(&disk).unwrap();
    let closed = closed_to_agents(&home);
    std::fs::remove_dir_all(&home).unwrap();
    assert_eq!(closed.folders[..2], [disk, home.join(".mobilecli")]);
    assert!(closed.files.contains(&home.join(".android/adbkey")));
    for port in [5037, 5554, 5555, 5585, 7813, 8554, 8584] {
        assert!(closed.ports.contains(&port), "{port}");
    }
}
