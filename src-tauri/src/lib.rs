pub mod accounts;
pub mod guard;
pub mod herdr;
pub mod links;
pub mod secrets;
pub mod slack;
pub mod space;

use std::collections::HashMap;
use std::path::PathBuf;
use std::sync::Mutex;

use serde::Serialize;
use tauri::ipc::Channel;
use tauri::{Manager, State, WebviewUrl, WebviewWindow, WebviewWindowBuilder, WindowEvent};

use accounts::AccountStatus;
use herdr::{Controller, Herdr, TerminalCommand};
use space::Space;

struct Terminal {
    pane: String,
    controller: Controller,
}

#[derive(Default)]
struct Terminals(Mutex<HashMap<Space, Terminal>>);

#[derive(Serialize)]
struct SpaceInfo {
    id: &'static str,
    title: &'static str,
    root: PathBuf,
}

/// Every command takes its space from the calling window, never from the page's arguments.
fn herdr_for(window: &WebviewWindow) -> Result<(Space, Herdr), String> {
    let space = Space::from_label(window.label()).ok_or("알 수 없는 창입니다.")?;
    let home = window.path().home_dir().map_err(|err| err.to_string())?;
    Ok((space, Herdr::new(&home, space)?))
}

#[tauri::command(async)]
fn open_terminal(
    window: WebviewWindow,
    terminals: State<'_, Terminals>,
    cols: u16,
    rows: u16,
    on_event: Channel<String>,
) -> Result<SpaceInfo, String> {
    let (space, herdr) = herdr_for(&window)?;
    let pane = herdr.ensure_pane()?;
    let controller = herdr.control(&pane, cols, rows, move |line| {
        let _ = on_event.send(line);
    })?;
    terminals
        .0
        .lock()
        .unwrap()
        .insert(space, Terminal { pane, controller });
    Ok(SpaceInfo {
        id: space.id(),
        title: space.title(),
        root: herdr.dirs().root.clone(),
    })
}

/// Runs on the main thread on purpose: async commands could reorder keystrokes.
#[tauri::command]
fn send_terminal(
    window: WebviewWindow,
    terminals: State<'_, Terminals>,
    command: TerminalCommand,
) -> Result<(), String> {
    let space = Space::from_label(window.label()).ok_or("알 수 없는 창입니다.")?;
    let mut terminals = terminals.0.lock().unwrap();
    let terminal = terminals
        .get_mut(&space)
        .ok_or("터미널이 연결되지 않았습니다.")?;
    terminal
        .controller
        .send(&command)
        .map_err(|err| format!("터미널 전송 실패: {err}"))
}

#[tauri::command(async)]
fn read_history(
    window: WebviewWindow,
    terminals: State<'_, Terminals>,
    lines: u32,
) -> Result<String, String> {
    let (space, herdr) = herdr_for(&window)?;
    let pane = terminals
        .0
        .lock()
        .unwrap()
        .get(&space)
        .map(|terminal| terminal.pane.clone())
        .ok_or("터미널이 연결되지 않았습니다.")?;
    herdr.history(&pane, lines)
}

#[tauri::command(async)]
fn account_status(window: WebviewWindow) -> Result<AccountStatus, String> {
    let (_, herdr) = herdr_for(&window)?;
    accounts::status(herdr.dirs())
}

pub fn run() {
    tauri::Builder::default()
        .manage(Terminals::default())
        .manage(slack::Connections::default())
        .invoke_handler(tauri::generate_handler![
            open_terminal,
            send_terminal,
            read_history,
            account_status,
            links::open_link,
            slack::slack_settings,
            slack::slack_connect,
            slack::slack_disconnect,
            slack::slack_enable,
            slack::slack_invited_channels,
            slack::slack_set_channels,
            slack::slack_messages,
            slack::slack_replies
        ])
        .setup(|app| {
            for (index, space) in Space::ALL.into_iter().enumerate() {
                let offset = 60.0 * index as f64;
                WebviewWindowBuilder::new(app, space.id(), WebviewUrl::default())
                    .title(format!("Deskweave · {}", space.title()))
                    .inner_size(960.0, 640.0)
                    .position(80.0 + offset, 80.0 + offset)
                    .build()?;
            }
            Ok(())
        })
        .on_window_event(|window, event| {
            if let (WindowEvent::Destroyed, Some(space)) =
                (event, Space::from_label(window.label()))
            {
                window.state::<Terminals>().0.lock().unwrap().remove(&space);
            }
        })
        .run(tauri::generate_context!())
        .expect("failed to run Deskweave");
}
