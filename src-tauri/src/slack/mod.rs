//! The optional Slack pane. It reads the channels the user picked for a space and never writes to
//! Slack: a token that is allowed to do more than read is refused when it is connected.

mod client;

use std::collections::HashMap;
use std::fs;
use std::io;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};

use serde::{Deserialize, Serialize};
use tauri::{Manager, State, WebviewWindow};

use crate::secrets;
use crate::space::{Space, SpaceDirs};
pub use client::{Client, Message, Page};

const TOKEN: &str = "slack-token";

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct SlackChannel {
    pub id: String,
    pub name: String,
}

/// Kept where agents cannot add a channel. The token is not here but in the keychain.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Settings {
    pub enabled: bool,
    /// The connected Slack workspace.
    pub team: Option<String>,
    pub channels: Vec<SlackChannel>,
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
            .and_then(|()| fs::write(settings_path(folder), bytes))
            .map_err(|err| format!("Slack 설정을 저장하지 못했습니다: {err}"))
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

/// One lock per space, so a slow answer in one window does not hold up the other.
#[derive(Default)]
pub struct Connections(Mutex<HashMap<Space, Arc<Mutex<Option<Client>>>>>);

struct Caller {
    space: Space,
    folder: PathBuf,
    client: Arc<Mutex<Option<Client>>>,
}

impl Caller {
    fn new(window: &WebviewWindow, connections: &Connections) -> Result<Self, String> {
        let space = Space::from_label(window.label()).ok_or("알 수 없는 창입니다.")?;
        let home = window.path().home_dir().map_err(|err| err.to_string())?;
        Ok(Self {
            space,
            folder: settings_folder(&SpaceDirs::new(&home, space))?,
            client: connections
                .0
                .lock()
                .unwrap()
                .entry(space)
                .or_default()
                .clone(),
        })
    }

    fn read<T>(
        &self,
        action: impl FnOnce(&mut Client, &Settings) -> Result<T, String>,
    ) -> Result<T, String> {
        let mut client = self.client.lock().unwrap();
        let settings = Settings::load(&self.folder)?;
        if !settings.enabled {
            return Err("Slack이 꺼져 있습니다.".to_string());
        }
        if client.is_none() {
            let token = secrets::get(self.space, TOKEN)?.ok_or("Slack이 연결되지 않았습니다.")?;
            *client = Some(Client::connect(&token)?);
        }
        action(client.as_mut().expect("connected above"), &settings)
    }

    fn change(&self, change: impl FnOnce(&mut Settings)) -> Result<Settings, String> {
        let _client = self.client.lock().unwrap();
        let mut settings = Settings::load(&self.folder)?;
        change(&mut settings);
        settings.save(&self.folder)?;
        Ok(settings)
    }
}

#[tauri::command(async)]
pub fn slack_settings(
    window: WebviewWindow,
    connections: State<'_, Connections>,
) -> Result<Settings, String> {
    Settings::load(&Caller::new(&window, &connections)?.folder)
}

#[tauri::command(async)]
pub fn slack_connect(
    window: WebviewWindow,
    connections: State<'_, Connections>,
    token: String,
) -> Result<Settings, String> {
    let caller = Caller::new(&window, &connections)?;
    let mut client = caller.client.lock().unwrap();
    let connected = Client::connect(&token)?;
    let settings = Settings {
        enabled: true,
        team: Some(connected.team.clone()),
        channels: Vec::new(),
    };
    secrets::set(caller.space, TOKEN, token.trim())?;
    settings.save(&caller.folder)?;
    *client = Some(connected);
    Ok(settings)
}

#[tauri::command(async)]
pub fn slack_disconnect(
    window: WebviewWindow,
    connections: State<'_, Connections>,
) -> Result<Settings, String> {
    let caller = Caller::new(&window, &connections)?;
    let mut client = caller.client.lock().unwrap();
    secrets::delete(caller.space, TOKEN)?;
    *client = None;
    let settings = Settings::default();
    settings.save(&caller.folder)?;
    Ok(settings)
}

#[tauri::command(async)]
pub fn slack_enable(
    window: WebviewWindow,
    connections: State<'_, Connections>,
    enabled: bool,
) -> Result<Settings, String> {
    Caller::new(&window, &connections)?.change(|settings| settings.enabled = enabled)
}

/// The channels the app was invited to and can therefore be added.
#[tauri::command(async)]
pub fn slack_invited_channels(
    window: WebviewWindow,
    connections: State<'_, Connections>,
) -> Result<Vec<SlackChannel>, String> {
    Caller::new(&window, &connections)?.read(|client, _| client.invited_channels())
}

#[tauri::command(async)]
pub fn slack_set_channels(
    window: WebviewWindow,
    connections: State<'_, Connections>,
    channels: Vec<SlackChannel>,
) -> Result<Settings, String> {
    Caller::new(&window, &connections)?.change(|settings| settings.channels = channels)
}

#[tauri::command(async)]
pub fn slack_messages(
    window: WebviewWindow,
    connections: State<'_, Connections>,
    channel: String,
    before: Option<String>,
) -> Result<Page, String> {
    Caller::new(&window, &connections)?.read(|client, settings| {
        settings.require_channel(&channel)?;
        client.messages(&channel, before.as_deref())
    })
}

#[tauri::command(async)]
pub fn slack_replies(
    window: WebviewWindow,
    connections: State<'_, Connections>,
    channel: String,
    thread: String,
) -> Result<Vec<Message>, String> {
    Caller::new(&window, &connections)?.read(|client, settings| {
        settings.require_channel(&channel)?;
        client.replies(&channel, &thread)
    })
}
