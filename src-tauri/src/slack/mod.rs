//! The optional connection to Slack and the agents that the user reaches there. Reading and writing
//! have a token each, and a token that is allowed to do more is refused when it is connected.
//! What comes in from Slack is shown, and the secretary tells of answers to its own messages. Nothing
//! in it starts or approves anything.

mod answers;
mod api;
mod client;
mod post;
mod sender;
mod watch;

use std::collections::HashMap;
use std::fs;
use std::io;
use std::path::{Path, PathBuf};
use std::sync::mpsc::{self, RecvTimeoutError};
use std::sync::{Arc, Mutex, MutexGuard};
use std::thread;
use std::time::{Duration, Instant};

use serde::{Deserialize, Serialize};
use tauri::{AppHandle, Manager, State, WebviewWindow};

use crate::desk::{now, Desks, Records};
use crate::records::{Send, Store};
use crate::secrets;
use crate::space::{replace_file, Space, SpaceDirs};
pub use answers::{Answers, Found};
pub use client::{Client, Message, Page, Poster};
pub(crate) use post::{approve, record_end, OPEN};
pub use post::{Decision, Post};
pub use sender::{Failed, Sender, MOST_CHARS};
pub use watch::{Connection, Status, Watch};

const TOKEN: &str = "slack-token";
const SEND_TOKEN: &str = "slack-send-token";
const LOOK_EVERY: Duration = Duration::from_secs(30);
/// After failures the time between two looks doubles up to this.
const LOOK_AT_LEAST: Duration = Duration::from_secs(5 * 60);

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct SlackChannel {
    pub id: String,
    pub name: String,
}

/// An AI outside that reads and writes in a channel.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct ChannelAgent {
    /// See `Poster`.
    pub id: String,
    pub name: String,
    pub channel: String,
    /// The secretary's messages to it go out without approval.
    pub automatic: bool,
    /// What the user would give it. The secretary may propose it for that without being told to.
    #[serde(default)]
    pub good_at: String,
}

/// Kept where agents cannot add a channel. The token is not here but in the keychain.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Settings {
    pub enabled: bool,
    /// The connected Slack workspace.
    pub team: Option<String>,
    pub team_id: Option<String>,
    pub channels: Vec<SlackChannel>,
    pub agents: Vec<ChannelAgent>,
    /// The Slack user in whose name messages are sent, if sending is connected.
    pub sender: Option<String>,
}

impl Settings {
    pub fn load(folder: &Path) -> Result<Self, String> {
        let path = settings_path(folder);
        match fs::read(&path) {
            Ok(bytes) => serde_json::from_slice(&bytes)
                .map_err(|err| format!("Slack 설정({})이 잘못되었습니다: {err}", path.display())),
            Err(err) if err.kind() == io::ErrorKind::NotFound => Ok(Self::default()),
            Err(err) => Err(format!("Slack 설정을 읽지 못했습니다: {err}")),
        }
    }

    pub fn save(&self, folder: &Path) -> Result<(), String> {
        let bytes = serde_json::to_vec_pretty(self).map_err(|err| err.to_string())?;
        fs::create_dir_all(folder)
            .and_then(|()| replace_file(&settings_path(folder), &bytes))
            .map_err(|err| format!("Slack 설정을 저장하지 못했습니다: {err}"))
    }

    pub fn agent(&self, channel: &str, id: &str) -> Option<&ChannelAgent> {
        let mut agents = self.agents.iter();
        agents.find(|agent| agent.channel == channel && agent.id == id)
    }

    /// Adds an agent, or replaces what is known about it.
    pub fn set_agent(&mut self, agent: ChannelAgent) {
        let known = self
            .agents
            .iter_mut()
            .find(|known| known.channel == agent.channel && known.id == agent.id);
        match known {
            Some(known) => *known = agent,
            None => self.agents.push(agent),
        }
    }

    pub fn require_channel(&self, id: &str) -> Result<(), String> {
        if self.channels.iter().any(|channel| channel.id == id) {
            return Ok(());
        }
        Err("추가하지 않은 채널입니다.".to_string())
    }
}

/// Earlier versions kept the settings in the space's own folder.
pub fn settings_folder(dirs: &SpaceDirs) -> Result<PathBuf, String> {
    let (before, now) = (settings_path(&dirs.root), settings_path(&dirs.settings));
    // Not a link, which could bring in a file of the other space.
    let is_file = fs::symlink_metadata(&before).is_ok_and(|found| found.is_file());
    if is_file && !now.exists() {
        fs::create_dir_all(&dirs.settings)
            .and_then(|()| fs::rename(&before, &now))
            .map_err(|err| format!("Slack 설정을 옮기지 못했습니다: {err}"))?;
    }
    Ok(dirs.settings.clone())
}

fn settings_path(folder: &Path) -> PathBuf {
    folder.join("slack.json")
}

/// One window's connection. `client` has a lock of its own per space, so a slow answer in one window
/// does not hold up the other.
struct Link {
    space: Space,
    folder: PathBuf,
    client: Mutex<Option<Client>>,
    watch: Arc<Watch>,
    /// Closed if the window's records are, because nothing goes out without a record.
    post: Result<Post, String>,
    store: Option<Arc<Store>>,
    wake: mpsc::Sender<()>,
}

impl Link {
    fn lock(&self) -> MutexGuard<'_, Option<Client>> {
        self.client.lock().unwrap_or_else(|err| err.into_inner())
    }

    fn read<T>(
        &self,
        action: impl FnOnce(&mut Client, &Settings) -> Result<T, String>,
    ) -> Result<T, String> {
        let mut client = self.lock();
        let settings = Settings::load(&self.folder)?;
        if !settings.enabled {
            return Err("Slack이 꺼져 있습니다.".to_string());
        }
        action(self.connected(&mut client)?, &settings)
    }

    fn connected<'a>(&self, client: &'a mut Option<Client>) -> Result<&'a mut Client, String> {
        if client.is_none() {
            let token = secrets::get(self.space, TOKEN)?.ok_or("Slack이 연결되지 않았습니다.")?;
            *client = Some(Client::connect(&token)?);
        }
        Ok(client.as_mut().expect("connected above"))
    }

    /// Changes the settings while nothing is read or sent.
    fn change(
        &self,
        change: impl FnOnce(&mut Settings) -> Result<(), String>,
    ) -> Result<Settings, String> {
        let settings = {
            let _client = self.lock();
            self.quiet(|| {
                let mut settings = Settings::load(&self.folder)?;
                change(&mut settings)?;
                settings.save(&self.folder)?;
                Ok::<_, String>(settings)
            })?
        };
        self.watch.reset(&settings);
        self.wake();
        Ok(settings)
    }

    fn quiet<T>(&self, action: impl FnOnce() -> T) -> T {
        match &self.post {
            Ok(post) => post.while_quiet(|_| action()),
            Err(_) => action(),
        }
    }

    fn post(&self) -> Result<&Post, String> {
        self.post.as_ref().map_err(Clone::clone)
    }

    fn wake(&self) {
        let _ = self.wake.send(());
    }

    /// Returns whether Slack answered, or did not have to.
    fn look(&self) -> bool {
        let mut client = self.lock();
        let settings = match Settings::load(&self.folder) {
            Ok(settings) => settings,
            Err(problem) => return self.watch.look(&Settings::default(), Err(problem)),
        };
        if settings.team.is_none() || !settings.enabled {
            self.watch.reset(&settings);
            return true;
        }
        self.watch.look(&settings, self.connected(&mut client))
    }
}

impl Link {
    /// Hands the secretary what came back to its messages.
    fn listen(&self, app: &AppHandle, answers: &mut Answers) -> Result<(), String> {
        let (Some(store), Some(desks)) = (&self.store, app.try_state::<Desks>()) else {
            return Ok(());
        };
        let (sends, known) = (store.sends()?, store.answers()?);
        let found = {
            let mut client = self.lock();
            let settings = Settings::load(&self.folder)?;
            if settings.team.is_none() || !settings.enabled {
                return Ok(());
            }
            let client = self.connected(&mut client)?;
            answers.look(client, &settings, &sends, &known, now(), Instant::now())
        };
        for Found { send, ts, text } in found {
            desks.hear(self.space, &send, &ts, &text)?;
        }
        Ok(())
    }
}

fn connect_sender(space: Space, folder: &Path) -> Result<Sender, String> {
    let token = secrets::get(space, SEND_TOKEN)?.ok_or("Slack 보내기가 연결되지 않았습니다.")?;
    let sender = Sender::connect(&token)?;
    require_team(&sender, &Settings::load(folder)?)?;
    Ok(sender)
}

/// The channels and rules were made for one Slack workspace.
fn require_team(sender: &Sender, settings: &Settings) -> Result<(), String> {
    if settings.team_id.as_deref() == Some(&sender.team_id) {
        return Ok(());
    }
    Err("읽기를 연결한 것과 다른 Slack 워크스페이스의 토큰입니다.".into())
}

/// Both windows' connections. Opened once, after the records.
pub struct Links(HashMap<Space, Arc<Link>>);

impl Links {
    pub fn open(app: &AppHandle, desks: &Desks) -> Result<Self, String> {
        let home = app.path().home_dir().map_err(|err| err.to_string())?;
        let mut links = HashMap::new();
        for space in Space::ALL {
            let folder = settings_folder(&SpaceDirs::new(&home, space))?;
            let watch = Arc::new(Watch::default());
            let store = desks.store(space);
            let post = store.clone().and_then(|store| {
                let (watch, settings) = (watch.clone(), folder.clone());
                let connect = move || connect_sender(space, &settings);
                Post::new(store, folder.clone(), connect, move |channel| {
                    watch.problem(channel)
                })
            });
            let (wake, woken) = mpsc::channel();
            let link = Arc::new(Link {
                space,
                folder,
                client: Mutex::default(),
                watch,
                post,
                store: store.ok(),
                wake,
            });
            links.insert(space, link.clone());
            let app = app.clone();
            thread::spawn(move || keep_looking(&app, &link, &woken));
        }
        Ok(Self(links))
    }

    /// Looks at the space's new messages soon.
    pub fn wake(&self, space: Space) {
        if let Some(link) = self.0.get(&space) {
            link.wake();
        }
    }

    fn of(&self, window: &WebviewWindow) -> Result<&Link, String> {
        Space::from_label(window.label())
            .and_then(|space| self.0.get(&space))
            .map(|link| &**link)
            .ok_or_else(|| "알 수 없는 창입니다.".to_string())
    }
}

fn keep_looking(app: &AppHandle, link: &Link, woken: &mpsc::Receiver<()>) {
    let mut pause = LOOK_EVERY;
    let mut next = Instant::now();
    let mut answers = Answers::default();
    loop {
        // The connection was changed, so what was known of it is gone.
        if link.watch.status().connection == Connection::Checking {
            next = Instant::now();
        }
        match woken.recv_timeout(next.saturating_duration_since(Instant::now())) {
            // Several at once count as one.
            Ok(()) => while woken.try_recv().is_ok() {},
            Err(RecvTimeoutError::Timeout) => {
                pause = match link.look() {
                    true => {
                        if let Err(err) = link.listen(app, &mut answers) {
                            eprintln!("could not look for answers: {err}");
                        }
                        LOOK_EVERY
                    }
                    false => (pause * 2).min(LOOK_AT_LEAST),
                };
                next = Instant::now() + pause;
            }
            Err(RecvTimeoutError::Disconnected) => return,
        }
        let Ok(post) = &link.post else { continue };
        match post.look_at_new() {
            Ok(true) => announce(app, link.space),
            Ok(false) => {}
            Err(err) => eprintln!("could not look at new messages: {err}"),
        }
    }
}

fn announce(app: &AppHandle, space: Space) {
    if let Some(desks) = app.try_state::<Desks>() {
        desks.announce(space);
    }
}

#[derive(Serialize)]
pub struct View {
    #[serde(flatten)]
    settings: Settings,
    status: Status,
}

/// The settings with how the connection is.
#[tauri::command(async)]
pub fn slack_settings(window: WebviewWindow, links: State<'_, Links>) -> Result<View, String> {
    links.of(&window)?.view()
}

impl Link {
    fn view(&self) -> Result<View, String> {
        Ok(View {
            settings: Settings::load(&self.folder)?,
            status: self.watch.status(),
        })
    }
}

#[tauri::command(async)]
pub fn slack_connect(
    window: WebviewWindow,
    links: State<'_, Links>,
    token: String,
) -> Result<View, String> {
    let link = links.of(&window)?;
    let connected = Client::connect(&token)?;
    // A sending token may belong to another workspace.
    link.forget_sender()?;
    secrets::set(link.space, TOKEN, token.trim())?;
    let connection = Settings {
        enabled: true,
        team: Some(connected.team.clone()),
        team_id: Some(connected.team_id.clone()),
        ..Settings::default()
    };
    *link.lock() = Some(connected);
    link.change(|settings| {
        *settings = connection;
        Ok(())
    })?;
    link.view()
}

#[tauri::command(async)]
pub fn slack_disconnect(window: WebviewWindow, links: State<'_, Links>) -> Result<View, String> {
    let link = links.of(&window)?;
    link.forget_sender()?;
    secrets::delete(link.space, TOKEN)?;
    link.change(|settings| {
        *settings = Settings::default();
        Ok(())
    })?;
    *link.lock() = None;
    link.view()
}

impl Link {
    fn forget_sender(&self) -> Result<(), String> {
        if let Ok(post) = &self.post {
            post.while_quiet(|sender| *sender = None);
        }
        secrets::delete(self.space, SEND_TOKEN)
    }
}

#[tauri::command(async)]
pub fn slack_enable(
    window: WebviewWindow,
    links: State<'_, Links>,
    enabled: bool,
) -> Result<View, String> {
    let link = links.of(&window)?;
    link.change(|settings| {
        settings.enabled = enabled;
        Ok(())
    })?;
    link.view()
}

/// The channels the app was invited to and can therefore be added.
#[tauri::command(async)]
pub fn slack_invited_channels(
    window: WebviewWindow,
    links: State<'_, Links>,
) -> Result<Vec<SlackChannel>, String> {
    links
        .of(&window)?
        .read(|client, _| client.invited_channels())
}

#[tauri::command(async)]
pub fn slack_set_channels(
    window: WebviewWindow,
    links: State<'_, Links>,
    channels: Vec<SlackChannel>,
) -> Result<View, String> {
    let link = links.of(&window)?;
    link.change(|settings| {
        settings
            .agents
            .retain(|agent| channels.iter().any(|channel| channel.id == agent.channel));
        settings.channels = channels;
        Ok(())
    })?;
    link.view()
}

/// Who could be added as an agent of a channel.
#[tauri::command(async)]
pub fn slack_posters(
    window: WebviewWindow,
    links: State<'_, Links>,
    channel: String,
) -> Result<Vec<Poster>, String> {
    links.of(&window)?.read(|client, settings| {
        settings.require_channel(&channel)?;
        client.posters(&channel)
    })
}

/// Adds an agent or changes whether it gets messages without approval.
#[tauri::command(async)]
pub fn slack_set_agent(
    window: WebviewWindow,
    links: State<'_, Links>,
    agent: ChannelAgent,
) -> Result<View, String> {
    let link = links.of(&window)?;
    link.change(|settings| {
        settings.require_channel(&agent.channel)?;
        let known = settings.agent(&agent.channel, &agent.id);
        let before = known.is_some_and(|known| known.automatic);
        if before != agent.automatic {
            link.note_rule(&agent)?;
        }
        settings.set_agent(agent);
        Ok(())
    })?;
    link.view()
}

#[tauri::command(async)]
pub fn slack_remove_agent(
    window: WebviewWindow,
    links: State<'_, Links>,
    channel: String,
    id: String,
) -> Result<View, String> {
    let link = links.of(&window)?;
    link.change(|settings| {
        settings
            .agents
            .retain(|agent| (&agent.channel, &agent.id) != (&channel, &id));
        Ok(())
    })?;
    link.view()
}

impl Link {
    fn note_rule(&self, agent: &ChannelAgent) -> Result<(), String> {
        self.post()?;
        match &self.store {
            Some(store) => store.note_rule(&agent.channel, &agent.id, agent.automatic),
            None => Ok(()),
        }
    }
}

#[tauri::command(async)]
pub fn slack_connect_sender(
    window: WebviewWindow,
    links: State<'_, Links>,
    token: String,
) -> Result<View, String> {
    let link = links.of(&window)?;
    let post = link.post()?;
    let connected = Sender::connect(&token)?;
    require_team(&connected, &Settings::load(&link.folder)?)?;
    secrets::set(link.space, SEND_TOKEN, token.trim())?;
    link.change(|settings| {
        settings.sender = Some(connected.user.clone());
        Ok(())
    })?;
    post.while_quiet(|sender| *sender = Some(connected));
    link.view()
}

/// Also takes back every permission to send without approval.
#[tauri::command(async)]
pub fn slack_disconnect_sender(
    window: WebviewWindow,
    links: State<'_, Links>,
) -> Result<View, String> {
    let link = links.of(&window)?;
    link.forget_sender()?;
    link.change(|settings| {
        settings.sender = None;
        for agent in &mut settings.agents {
            if agent.automatic {
                agent.automatic = false;
                link.note_rule(agent)?;
            }
        }
        Ok(())
    })?;
    link.view()
}

/// Sends what the user wrote to an agent.
#[tauri::command(async)]
pub fn slack_send(
    window: WebviewWindow,
    links: State<'_, Links>,
    request_id: String,
    channel: String,
    agent: String,
    text: String,
) -> Result<Send, String> {
    let link = links.of(&window)?;
    let sent = link.post()?.send(&request_id, &channel, &agent, &text);
    announce(window.app_handle(), link.space);
    sent
}

/// What the user decided about a message that waits or did not go out.
#[tauri::command(async)]
pub fn slack_decide(
    window: WebviewWindow,
    links: State<'_, Links>,
    send: String,
    decision: Decision,
    text: String,
) -> Result<Send, String> {
    let link = links.of(&window)?;
    let decided = link.post()?.decide(&send, decision, &text);
    announce(window.app_handle(), link.space);
    decided
}

#[tauri::command(async)]
pub fn slack_messages(
    window: WebviewWindow,
    links: State<'_, Links>,
    channel: String,
    before: Option<String>,
) -> Result<Page, String> {
    links.of(&window)?.read(|client, settings| {
        settings.require_channel(&channel)?;
        client.messages(&channel, before.as_deref())
    })
}

#[tauri::command(async)]
pub fn slack_replies(
    window: WebviewWindow,
    links: State<'_, Links>,
    channel: String,
    thread: String,
) -> Result<Vec<Message>, String> {
    links.of(&window)?.read(|client, settings| {
        settings.require_channel(&channel)?;
        client.replies(&channel, &thread)
    })
}
