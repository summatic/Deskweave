//! The optional connection to the user's KakaoTalk, which runs in an Android virtual device. Kakao
//! offers no way in for this, so the app reads the screen and presses what a person would press.
//! Only the personal window has it. Agents see the rooms that the user picked and nothing else, and
//! nothing goes out that the user did not approve. What other people wrote is never an instruction.

mod phone;
mod screen;
mod talk;

use std::collections::HashMap;
use std::fs;
use std::io;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex, MutexGuard};
use std::thread;
use std::time::Duration;

use serde::{Deserialize, Serialize};
use tauri::{AppHandle, Manager, State, WebviewWindow};

use crate::desk::Desks;
use crate::device::Device;
use crate::records::{Send, Step, Store};
use crate::slack::{approve, record_end, Decision, Failed, OPEN};
use crate::space::{replace_file, Space, SpaceDirs};
pub use phone::{Phone, VirtualPhone};
pub use screen::{Element, Rect, Room};

/// What messages to rooms have as their channel in the records. The room is the agent there.
pub const CHANNEL: &str = "kakaotalk";
pub const NAME: &str = "카카오톡";
pub const MOST_CHARS: usize = 1_000;
const LOOK_EVERY: Duration = Duration::from_secs(15);
/// So many messages of a room are kept in mind until the app closes.
const MOST_KEPT: usize = 30;

/// How the secretary names a room.
pub fn address(room: &str) -> String {
    format!("{CHANNEL}/{room}")
}

/// Kept where agents cannot pick a room.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Settings {
    pub enabled: bool,
    /// The names of the rooms that agents may see. KakaoTalk shows no other mark of a room.
    pub rooms: Vec<String>,
}

impl Settings {
    pub fn load(folder: &Path) -> Result<Self, String> {
        match fs::read(settings_path(folder)) {
            Ok(bytes) => serde_json::from_slice(&bytes)
                .map_err(|err| format!("카카오톡 설정이 잘못되었습니다: {err}")),
            Err(err) if err.kind() == io::ErrorKind::NotFound => Ok(Self::default()),
            Err(err) => Err(format!("카카오톡 설정을 읽지 못했습니다: {err}")),
        }
    }

    pub fn save(&self, folder: &Path) -> Result<(), String> {
        let bytes = serde_json::to_vec_pretty(self).map_err(|err| err.to_string())?;
        fs::create_dir_all(folder)
            .and_then(|()| replace_file(&settings_path(folder), &bytes))
            .map_err(|err| format!("카카오톡 설정을 저장하지 못했습니다: {err}"))
    }

    fn require(&self, room: &str) -> Result<(), String> {
        if !self.enabled {
            return Err("카카오톡 연결이 꺼져 있습니다.".into());
        }
        if !self.rooms.iter().any(|known| known == room) {
            return Err("카카오톡 창에서 고르지 않은 방입니다.".into());
        }
        Ok(())
    }
}

fn settings_path(folder: &Path) -> PathBuf {
    folder.join("kakao.json")
}

#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct Message {
    pub text: String,
    /// As KakaoTalk writes it. Empty if it is not known.
    pub time: String,
}

/// What a picked room said lately, the newest last.
#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct Heard {
    pub room: String,
    pub messages: Vec<Message>,
}

#[derive(Clone, Default)]
struct Known {
    /// All rooms in view, for the user to pick from.
    rooms: Vec<Room>,
    messages: HashMap<String, Vec<Message>>,
    problem: Option<String>,
    room_open: bool,
}

/// What was read, only in memory. The desk looks here for what the secretary may know.
#[derive(Default)]
pub struct Seen(Mutex<Known>);

impl Seen {
    fn lock(&self) -> MutexGuard<'_, Known> {
        self.0.lock().unwrap_or_else(|err| err.into_inner())
    }

    pub fn heard(&self) -> Vec<Heard> {
        let known = self.lock();
        let heard = known.messages.iter().map(|(room, messages)| Heard {
            room: room.clone(),
            messages: messages.clone(),
        });
        let mut heard: Vec<Heard> = heard.collect();
        heard.sort_by(|a, b| a.room.cmp(&b.room));
        heard
    }

    /// The list shows the last message of each room, so one that was followed by another between
    /// two looks is missed.
    fn take(&self, picked: &[String], rooms: Vec<Room>) {
        let mut known = self.lock();
        for room in rooms.iter().filter(|room| picked.contains(&room.name)) {
            let before = known.rooms.iter().find(|it| it.name == room.name);
            // Not by the time, which turns from an hour into a day without a new message.
            let same = before.is_some_and(|it| it.last == room.last && room.count() <= it.count());
            let kept = known.messages.entry(room.name.clone()).or_default();
            if room.last.is_empty() || (same && !kept.is_empty()) {
                continue;
            }
            kept.push(Message {
                text: room.last.clone(),
                time: room.time.clone(),
            });
            let old = kept.len().saturating_sub(MOST_KEPT);
            kept.drain(..old);
        }
        known.rooms = rooms;
        known.problem = None;
    }
}

type Connect = dyn Fn() -> Result<Box<dyn Phone>, String> + std::marker::Send + Sync;

/// Reads and sends for one window.
pub struct Service {
    folder: PathBuf,
    store: Arc<Store>,
    seen: Arc<Seen>,
    /// Held while the device is used and while the settings change, so that nothing goes out by a
    /// permission that was already taken back.
    phone: Mutex<Option<Box<dyn Phone>>>,
    connect: Box<Connect>,
    /// While a room is opened or written in. The user's touches would get in the way.
    pressing: AtomicBool,
}

#[derive(Serialize)]
pub struct View {
    #[serde(flatten)]
    settings: Settings,
    /// Why nothing can be read now.
    problem: Option<String>,
    /// Whether a room is open in the device, where everything that comes in counts as read.
    room_open: bool,
    /// What the user can pick from.
    seen: Vec<Room>,
    heard: Vec<Heard>,
}

impl Service {
    pub fn new(
        folder: PathBuf,
        store: Arc<Store>,
        seen: Arc<Seen>,
        connect: impl Fn() -> Result<Box<dyn Phone>, String> + std::marker::Send + Sync + 'static,
    ) -> Self {
        Self {
            folder,
            store,
            seen,
            phone: Mutex::default(),
            connect: Box::new(connect),
            pressing: AtomicBool::new(false),
        }
    }

    fn lock(&self) -> MutexGuard<'_, Option<Box<dyn Phone>>> {
        self.phone.lock().unwrap_or_else(|err| err.into_inner())
    }

    fn connected<'a>(
        &self,
        phone: &'a mut Option<Box<dyn Phone>>,
    ) -> Result<&'a mut dyn Phone, String> {
        if phone.is_none() {
            *phone = Some((self.connect)()?);
        }
        Ok(&mut **phone.as_mut().expect("connected above"))
    }

    pub fn view(&self) -> Result<View, String> {
        let settings = Settings::load(&self.folder)?;
        let heard = self.seen.heard();
        let known = self.seen.lock().clone();
        Ok(View {
            settings,
            problem: known.problem,
            room_open: known.room_open,
            seen: known.rooms,
            heard,
        })
    }

    /// Looks at the list of rooms, without opening one.
    pub fn look(&self) -> Result<(), String> {
        let mut phone = self.lock();
        let settings = Settings::load(&self.folder)?;
        if !settings.enabled {
            return Ok(());
        }
        let rooms = self.connected(&mut phone).and_then(talk::rooms);
        match rooms {
            Ok((rooms, open)) => {
                self.seen.take(&settings.rooms, rooms);
                self.seen.lock().room_open = open;
            }
            Err(problem) => self.seen.lock().problem = Some(problem),
        }
        Ok(())
    }

    pub fn enable(&self, enabled: bool) -> Result<(), String> {
        let _phone = self.lock();
        let mut settings = Settings::load(&self.folder)?;
        settings.enabled = enabled;
        settings.save(&self.folder)?;
        if !enabled {
            *self.seen.lock() = Known::default();
        }
        Ok(())
    }

    pub fn set_room(&self, room: &str, picked: bool) -> Result<(), String> {
        let _phone = self.lock();
        let mut settings = Settings::load(&self.folder)?;
        let mut known = self.seen.lock();
        settings.rooms.retain(|it| it != room);
        if picked {
            if !known.rooms.iter().any(|it| it.name == room) {
                return Err("채팅 목록에 없는 방입니다.".into());
            }
            settings.rooms.push(room.to_string());
        }
        settings.save(&self.folder)?;
        if !picked {
            known.messages.remove(room);
        }
        Ok(())
    }

    pub fn open(&self) -> Result<(), String> {
        self.connected(&mut self.lock())?.open()
    }

    pub fn is_pressing(&self) -> bool {
        self.pressing.load(Ordering::Relaxed)
    }

    fn press<T>(&self, action: impl FnOnce() -> T) -> T {
        self.pressing.store(true, Ordering::Relaxed);
        let done = action();
        self.pressing.store(false, Ordering::Relaxed);
        done
    }

    /// Opens a room for what is in view there. Its messages count as read from then on.
    pub fn read(&self, room: &str) -> Result<(), String> {
        let mut phone = self.lock();
        Settings::load(&self.folder)?.require(room)?;
        let phone = self.connected(&mut phone)?;
        let messages = self.press(|| talk::read(phone, room))?;
        let messages = messages.into_iter().map(|text| Message {
            text,
            time: String::new(),
        });
        let messages: Vec<Message> = messages.collect();
        self.seen.lock().messages.insert(room.to_string(), messages);
        Ok(())
    }

    /// What the user decided about a message that waits or did not go out.
    pub fn decide(&self, id: &str, decision: Decision, text: &str) -> Result<Send, String> {
        use crate::records::SendState::Dropped;
        if decision == Decision::Drop {
            return self.store.step_send(id, OPEN, &Step::to(Dropped));
        }
        let mut phone = self.lock();
        let send = self.store.send(id)?;
        if send.channel != CHANNEL {
            return Err("카카오톡으로 보내는 글이 아닙니다.".into());
        }
        Settings::load(&self.folder)?.require(&send.agent)?;
        let send = approve(&self.store, send, text, MOST_CHARS)?;
        let sent = self
            .connected(&mut phone)
            .map_err(Failed::NotSent)
            .and_then(|phone| self.press(|| talk::send(phone, &send.agent, &send.text)));
        record_end(&self.store, &send, sent.as_ref().map(|()| None))
    }
}

/// The personal window's connection. Closed if the window's records are, because nothing goes out
/// without a record.
pub struct Kakao(Result<Arc<Service>, String>);

impl Kakao {
    pub fn open(app: &AppHandle, desks: &Desks) -> Result<Self, String> {
        let home = app.path().home_dir().map_err(|err| err.to_string())?;
        let dirs = SpaceDirs::new(&home, Space::Personal);
        let parts = desks
            .store(Space::Personal)
            .and_then(|store| Ok((store, desks.rooms(Space::Personal)?)));
        let service = parts.map(|(store, seen)| {
            let folder = dirs.settings.clone();
            let connect = move || {
                VirtualPhone::new(&home, &dirs).map(|phone| Box::new(phone) as Box<dyn Phone>)
            };
            Arc::new(Service::new(folder, store, seen, connect))
        });
        if let Ok(service) = &service {
            let service = service.clone();
            thread::spawn(move || loop {
                if let Err(err) = service.look() {
                    eprintln!("could not look at KakaoTalk: {err}");
                }
                thread::sleep(LOOK_EVERY);
            });
        }
        Ok(Self(service))
    }

    pub fn is_pressing(&self) -> bool {
        self.0.as_ref().is_ok_and(|service| service.is_pressing())
    }

    fn of(&self, window: &WebviewWindow) -> Result<&Service, String> {
        if Space::from_label(window.label()) != Some(Space::Personal) {
            return Err("카카오톡은 이 창에서 쓸 수 없습니다. 다른 창에서 쓰세요.".into());
        }
        self.0.as_deref().map_err(Clone::clone)
    }
}

#[tauri::command(async)]
pub fn kakao_view(window: WebviewWindow, kakao: State<'_, Kakao>) -> Result<View, String> {
    kakao.of(&window)?.view()
}

#[tauri::command(async)]
pub fn kakao_enable(
    window: WebviewWindow,
    kakao: State<'_, Kakao>,
    device: State<'_, Device>,
    enabled: bool,
) -> Result<View, String> {
    let service = kakao.of(&window)?;
    service.enable(enabled)?;
    if enabled {
        device.start(false);
    }
    service.look()?;
    service.view()
}

#[tauri::command(async)]
pub fn kakao_set_room(
    window: WebviewWindow,
    kakao: State<'_, Kakao>,
    room: String,
    picked: bool,
) -> Result<View, String> {
    let service = kakao.of(&window)?;
    service.set_room(&room, picked)?;
    service.look()?;
    service.view()
}

/// Shows KakaoTalk in the device. One that is off starts with what it showed last.
#[tauri::command(async)]
pub fn kakao_open(
    window: WebviewWindow,
    kakao: State<'_, Kakao>,
    device: State<'_, Device>,
) -> Result<(), String> {
    let service = kakao.of(&window)?;
    match device.is_ready() {
        true => service.open(),
        false => Ok(()),
    }
}

#[tauri::command(async)]
pub fn kakao_read(
    window: WebviewWindow,
    kakao: State<'_, Kakao>,
    room: String,
) -> Result<View, String> {
    let service = kakao.of(&window)?;
    service.read(&room)?;
    service.view()
}

#[tauri::command(async)]
pub fn kakao_decide(
    window: WebviewWindow,
    kakao: State<'_, Kakao>,
    send: String,
    decision: Decision,
    text: String,
) -> Result<Send, String> {
    let decided = kakao.of(&window)?.decide(&send, decision, &text);
    if let Some(desks) = window.try_state::<Desks>() {
        desks.announce(Space::Personal);
    }
    decided
}
