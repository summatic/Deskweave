//! The optional connection to the user's KakaoTalk, which runs in an Android virtual device. Kakao
//! offers no way in for this, so the app reads the screen and presses what a person would press.
//! Only the personal window has it. Agents see the rooms that the user picked and nothing else, and
//! nothing goes out that the user did not approve. What other people wrote is never an instruction.

mod notice;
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

pub use crate::core::talk::{Heard, Message, KAKAO as CHANNEL, MOST_CHARS_IN_KAKAO as MOST_CHARS};
use crate::desk::{Desks, Records};
use crate::device::Device;
use crate::records::{Send, Step, Store};
use crate::slack::{approve, record_end, Decision, Failed, OPEN};
use crate::space::{replace_file, Space, SpaceDirs};
use notice::Notice;
pub use phone::{Phone, VirtualPhone};
pub use screen::{Element, Rect, Room};

pub const NAME: &str = "카카오톡";
/// A notification shows only the newest message of its room, so it is read often.
const NOTICES_EVERY: Duration = Duration::from_secs(3);
/// The list of rooms takes longer to read, so it is read once in so many times.
const TIMES_PER_LOOK: usize = 5;

/// Kept where agents cannot pick a room.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Settings {
    pub enabled: bool,
    /// The names of the rooms that agents may see. KakaoTalk shows no other mark of a room.
    pub rooms: Vec<String>,
    /// Every room that comes into view is picked by itself.
    pub all: Option<All>,
}

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct All {
    /// The rooms that the user picked before, for when this ends.
    before: Vec<String>,
    /// What the user took off since.
    left_out: Vec<String>,
}

impl Settings {
    /// Returns whether there were new ones to pick.
    fn pick_all(&mut self, seen: &[&str]) -> bool {
        let Some(all) = &self.all else {
            return false;
        };
        let count = self.rooms.len();
        for name in seen {
            // Nobody could tell which of two rooms a message is for.
            let twice = seen.iter().filter(|it| *it == name).count() > 1;
            let known = |rooms: &[String]| rooms.iter().any(|it| it == name);
            if !twice && !known(&all.left_out) && !known(&self.rooms) {
                self.rooms.push(name.to_string());
            }
        }
        self.rooms.len() > count
    }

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

    fn is_left_out(&self, room: &str) -> bool {
        let left_out = self.all.as_ref().map(|all| &all.left_out);
        left_out.is_some_and(|rooms| rooms.iter().any(|it| it == room))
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

#[derive(Clone, Default)]
struct Known {
    /// All rooms in view, for the user to pick from.
    rooms: Vec<Room>,
    problem: Option<String>,
    room_open: bool,
    /// How many messages of each room came from notifications since the last look at the list.
    noticed: HashMap<String, u32>,
    /// What the list shows for a message that came from a notification, where it may have other
    /// words, such as for a photo.
    listed: HashMap<String, String>,
}

impl Known {
    fn names(&self) -> Vec<&str> {
        self.rooms.iter().map(|it| it.name.as_str()).collect()
    }
}

type Connect = dyn Fn() -> Result<Box<dyn Phone>, String> + std::marker::Send + Sync;

/// Reads and sends for one window.
pub struct Service {
    folder: PathBuf,
    store: Arc<Store>,
    /// Only in memory, unlike the messages of the rooms.
    known: Mutex<Known>,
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
    heard: Vec<Shown>,
}

/// A room as the user sees it, with the writers apart from what they wrote.
#[derive(Serialize)]
struct Shown {
    room: String,
    messages: Vec<Written>,
}

#[derive(Serialize)]
struct Written {
    by: Option<String>,
    #[serde(flatten)]
    message: Message,
}

impl Shown {
    fn of(Heard { room, messages }: Heard) -> Self {
        let written = |mut message: Message| {
            let by = message.by.take();
            let named = by.as_ref().filter(|by| **by != room);
            let words = named.and_then(|by| message.text.strip_prefix(&format!("{by}: ")));
            if let Some(words) = words {
                message.text = words.to_string();
            }
            Written { by, message }
        };
        let messages = messages.into_iter().map(written).collect();
        Self { room, messages }
    }
}

impl Service {
    pub fn new(
        folder: PathBuf,
        store: Arc<Store>,
        connect: impl Fn() -> Result<Box<dyn Phone>, String> + std::marker::Send + Sync + 'static,
    ) -> Self {
        Self {
            folder,
            store,
            known: Mutex::default(),
            phone: Mutex::default(),
            connect: Box::new(connect),
            pressing: AtomicBool::new(false),
        }
    }

    fn lock(&self) -> MutexGuard<'_, Option<Box<dyn Phone>>> {
        self.phone.lock().unwrap_or_else(|err| err.into_inner())
    }

    fn known(&self) -> MutexGuard<'_, Known> {
        self.known.lock().unwrap_or_else(|err| err.into_inner())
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
        let heard = self.store.heard(&settings.rooms, "")?;
        let known = self.known().clone();
        Ok(View {
            settings,
            problem: known.problem,
            room_open: known.room_open,
            seen: known.rooms,
            heard: heard.into_iter().map(Shown::of).collect(),
        })
    }

    /// Looks at the list of rooms, without opening one.
    pub fn look(&self) -> Result<(), String> {
        let mut phone = self.lock();
        let mut settings = Settings::load(&self.folder)?;
        if !settings.enabled {
            return Ok(());
        }
        // First, because they have the whole text and count as one with what the list shows.
        let notices = self.take_notices(&mut phone, &mut settings);
        let rooms = self.connected(&mut phone).and_then(talk::rooms);
        match rooms {
            Ok((rooms, open)) => {
                if let Err(err) = notices {
                    eprintln!("could not read KakaoTalk's notifications: {err}");
                }
                let names: Vec<&str> = rooms.iter().map(|it| it.name.as_str()).collect();
                if settings.pick_all(&names) {
                    settings.save(&self.folder)?;
                }
                self.take(&settings.rooms, rooms)?;
                self.known().room_open = open;
            }
            Err(problem) => self.known().problem = Some(problem),
        }
        Ok(())
    }

    /// Keeps what KakaoTalk's notifications say, without pressing them.
    pub fn look_at_notices(&self) -> Result<(), String> {
        let mut phone = self.lock();
        let mut settings = Settings::load(&self.folder)?;
        match settings.enabled {
            true => self.take_notices(&mut phone, &mut settings),
            false => Ok(()),
        }
    }

    /// Also of rooms that were not picked, which agents do not get, but not of those left out.
    fn take_notices(
        &self,
        phone: &mut Option<Box<dyn Phone>>,
        settings: &mut Settings,
    ) -> Result<(), String> {
        let shown = self.connected(phone)?.notices()?;
        let notices: Vec<Notice> = shown.iter().filter_map(|it| Notice::read(it)).collect();
        let mut known = self.known();
        let mut names = known.names();
        let unseen = notices.iter().map(|it| it.room.as_str());
        names.extend(unseen.filter(|room| known.rooms.iter().all(|it| it.name != *room)));
        if settings.pick_all(&names) {
            settings.save(&self.folder)?;
        }
        for notice in notices {
            let Notice {
                room,
                sender,
                text,
                log,
            } = &notice;
            if settings.is_left_out(room) {
                continue;
            }
            let sender = sender.as_deref();
            let same = |kept: &str| talk::is_shown_as(text, kept);
            if self.store.notice_in_room(room, sender, text, *log, same)? {
                *known.noticed.entry(room.clone()).or_default() += 1;
            }
        }
        Ok(())
    }

    /// The list shows the last message of each room, so one that was followed by another between
    /// two looks is missed, unless a notification had it.
    fn take(&self, picked: &[String], rooms: Vec<Room>) -> Result<(), String> {
        let mut known = self.known();
        // The newest is on top of the list.
        for room in rooms.iter().rev().filter(|it| picked.contains(&it.name)) {
            let before = known.rooms.iter().find(|it| it.name == room.name);
            let noticed = known.noticed.get(&room.name).copied().unwrap_or(0);
            let is_noticed = noticed > 0
                && room.count() > 0
                && before.is_none_or(|it| room.count() <= it.count() + noticed);
            // Not by the time, which turns from an hour into a day without a new message.
            let more = before.is_some_and(|it| room.count() > it.count() + noticed);
            if is_noticed {
                known.listed.insert(room.name.clone(), room.last.clone());
                continue;
            }
            if !more && known.listed.get(&room.name) == Some(&room.last) {
                continue;
            }
            known.listed.remove(&room.name);
            let kept = self.store.last_in_room(&room.name)?;
            // The room may have been open for reading, where the message was not cut.
            let kept = kept.is_some_and(|kept| talk::is_shown_as(&kept, &room.last));
            if !room.last.is_empty() && (!kept || more) {
                self.store.add_to_room(&room.name, &room.last, &room.time)?;
            }
        }
        known.rooms = rooms;
        known.noticed.clear();
        known.problem = None;
        Ok(())
    }

    pub fn enable(&self, enabled: bool) -> Result<(), String> {
        let _phone = self.lock();
        let mut settings = Settings::load(&self.folder)?;
        settings.enabled = enabled;
        settings.save(&self.folder)?;
        if !enabled {
            *self.known() = Known::default();
        }
        Ok(())
    }

    /// Picks every room in view, now and later. Its end brings back what was picked before.
    pub fn set_all(&self, all: bool) -> Result<(), String> {
        let _phone = self.lock();
        let mut settings = Settings::load(&self.folder)?;
        let known = self.known();
        match settings.all.take() {
            None if all => {
                settings.all = Some(All {
                    before: settings.rooms.clone(),
                    left_out: Vec::new(),
                });
                settings.pick_all(&known.names());
            }
            Some(ended) if !all => settings.rooms = ended.before,
            same => settings.all = same,
        }
        settings.save(&self.folder)?;
        Ok(())
    }

    pub fn set_room(&self, room: &str, picked: bool) -> Result<(), String> {
        let _phone = self.lock();
        let mut settings = Settings::load(&self.folder)?;
        let known = self.known();
        settings.rooms.retain(|it| it != room);
        let mut left_out = false;
        if let Some(all) = &mut settings.all {
            left_out = all.left_out.iter().any(|it| it == room);
            all.left_out.retain(|it| it != room);
            if !picked {
                all.before.retain(|it| it != room);
                all.left_out.push(room.to_string());
            }
        }
        if picked {
            if !left_out && !known.rooms.iter().any(|it| it.name == room) {
                return Err("채팅 목록에 없는 방입니다.".into());
            }
            settings.rooms.push(room.to_string());
        }
        settings.save(&self.folder)?;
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
        self.store.see_room(room, &messages, talk::is_shown_as)
    }

    /// The last messages that are in the list right now are read again.
    pub fn forget(&self) -> Result<(), String> {
        let _phone = self.lock();
        let mut known = self.known();
        known.noticed.clear();
        known.listed.clear();
        self.store.forget_rooms()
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
        let service = desks.store(Space::Personal).map(|store| {
            let folder = dirs.settings.clone();
            let connect = move || {
                VirtualPhone::new(&home, &dirs).map(|phone| Box::new(phone) as Box<dyn Phone>)
            };
            Arc::new(Service::new(folder, store, connect))
        });
        if let Ok(service) = &service {
            let service = service.clone();
            thread::spawn(move || loop {
                if let Err(err) = service.look() {
                    eprintln!("could not look at KakaoTalk: {err}");
                }
                for _ in 1..TIMES_PER_LOOK {
                    thread::sleep(NOTICES_EVERY);
                    // What goes wrong here shows at the next look.
                    let _ = service.look_at_notices();
                }
                thread::sleep(NOTICES_EVERY);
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
pub fn kakao_set_all(
    window: WebviewWindow,
    kakao: State<'_, Kakao>,
    all: bool,
) -> Result<View, String> {
    let service = kakao.of(&window)?;
    service.set_all(all)?;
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
pub fn kakao_forget(window: WebviewWindow, kakao: State<'_, Kakao>) -> Result<View, String> {
    let service = kakao.of(&window)?;
    service.forget()?;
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
