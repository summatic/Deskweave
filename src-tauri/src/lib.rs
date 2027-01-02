pub mod accounts;
pub mod agents;
pub mod apply;
pub mod attachments;
pub mod attention;
mod awake;
pub mod background;
pub mod bots;
pub mod brain;
pub mod browser;
pub mod chain;
pub mod changes;
pub mod contacts;
pub mod core;
pub mod desk;
pub mod device;
pub mod documents;
pub mod drive;
pub mod evoroute;
pub mod github;
pub mod golden;
pub mod guard;
pub mod herdr;
pub mod history;
pub mod instructions;
pub mod joined;
pub mod kakao;
pub mod knowledge;
pub mod language;
pub mod layout;
pub mod learn;
pub mod links;
pub mod login;
pub mod login_item;
pub mod machine;
pub mod mcp;
#[cfg(target_os = "macos")]
mod menu;
pub mod models;
pub mod network;
mod notify;
mod own_checks;
pub mod preferences;
pub mod publish;
pub mod pulls;
pub mod reader;
pub mod records;
pub mod review;
pub mod runs;
pub mod schedules;
pub mod secrets;
pub mod slack;
pub mod space;
pub mod storage;
pub mod sync;
pub mod workflows;

pub use crate::core::{balance, lead, memory, secretary};

use std::collections::HashMap;
use std::path::PathBuf;
use std::sync::atomic::{AtomicU32, Ordering};
use std::sync::Mutex;

use serde::Serialize;
use tauri::ipc::Channel;
use tauri::{
    http, AppHandle, Manager, RunEvent, State, UriSchemeContext, WebviewUrl, WebviewWindow,
    WebviewWindowBuilder, WindowEvent, Wry,
};

use tauri_plugin_window_state::StateFlags;

use accounts::{AccountStatus, Connections};
use browser::Browsers;
use desk::Desks;
use device::Device;
use documents::{Listing, Source};
use herdr::{Controller, Herdr, TerminalCommand};
use history::Histories;
use language::Language;
use login::{Agent, LoginEvent, Logins};
use machine::Machine;
use models::Models;
use preferences::General;
use space::{Space, SpaceDirs};

/// One terminal shown in one window. The ID belongs to the view and not to the terminal, so closing
/// an old view cannot cut off a newer one of the same terminal.
struct View {
    space: Space,
    /// Its name, as `Herdr::of` takes it.
    pane: String,
    controller: Controller,
}

#[derive(Default)]
struct Views {
    next_id: AtomicU32,
    open: Mutex<HashMap<u32, View>>,
    /// Held while preparing a space, starting a server or creating a terminal, so that panes opening
    /// together do not start two servers.
    starting: Mutex<()>,
    /// The same for the other machines, which can take long to answer.
    starting_far: Mutex<()>,
}

impl Views {
    fn with<T>(
        &self,
        window: &WebviewWindow,
        view: u32,
        action: impl FnOnce(&mut View) -> T,
    ) -> Result<T, String> {
        let space = space_of(window)?;
        let mut open = self.open.lock().unwrap();
        let view = open
            .get_mut(&view)
            .filter(|view| view.space == space)
            .ok_or("터미널이 연결되지 않았습니다.")?;
        Ok(action(view))
    }
}

#[derive(Serialize)]
struct SpaceInfo {
    id: &'static str,
    title: String,
    root: PathBuf,
}

#[derive(Serialize)]
struct OpenedTerminal {
    view: u32,
    terminal: String,
}

#[derive(Serialize)]
struct RunningTerminal {
    terminal: String,
    program: Option<String>,
}

/// Every command takes its space from the calling window, never from the page's arguments.
fn space_of(window: &WebviewWindow) -> Result<Space, String> {
    Space::from_label(window.label()).ok_or_else(|| "알 수 없는 창입니다.".to_string())
}

fn home_of(window: &WebviewWindow) -> Result<PathBuf, String> {
    window.path().home_dir().map_err(|err| err.to_string())
}

pub(crate) fn dirs_of(window: &WebviewWindow) -> Result<SpaceDirs, String> {
    Ok(SpaceDirs::new(&home_of(window)?, space_of(window)?))
}

/// The Herdr of the terminal `name`, and what that one calls it.
fn herdr_of<'a>(window: &WebviewWindow, name: &'a str) -> Result<(Herdr, &'a str), String> {
    Herdr::of(&home_of(window)?, space_of(window)?, name)
}

#[tauri::command]
fn space_info(window: WebviewWindow) -> Result<SpaceInfo, String> {
    let dirs = dirs_of(&window)?;
    Ok(SpaceInfo {
        id: dirs.space.id(),
        title: dirs.name(),
        root: dirs.root,
    })
}

/// Returns the name as it is shown from now on.
#[tauri::command]
fn rename_space(window: WebviewWindow, name: String) -> Result<String, String> {
    let dirs = dirs_of(&window)?;
    dirs.rename(&name)
        .map_err(|err| format!("창 이름을 저장하지 못했습니다: {err}"))?;
    let name = dirs.name();
    let _ = window.set_title(&window_title(&name));
    Ok(name)
}

/// Opens the pages of both windows again, because much of what they show is made only once.
#[tauri::command(async)]
fn set_language(
    app: AppHandle,
    views: State<'_, Views>,
    logins: State<'_, Logins>,
    language: Language,
) -> Result<(), String> {
    let home = app.path().home_dir().map_err(|err| err.to_string())?;
    General {
        language,
        ..General::of(&home)
    }
    .save(&home)?;
    language::start(language);
    for space in Space::ALL {
        let Some(window) = app.get_webview_window(space.id()) else {
            continue;
        };
        // The new page connects to its terminals itself.
        views
            .open
            .lock()
            .unwrap()
            .retain(|_, view| view.space != space);
        logins.cancel_all(space);
        let _ = window.set_title(&window_title(&SpaceDirs::new(&home, space).name()));
        let mut page = window.url().map_err(|err| err.to_string())?;
        page.set_query(Some(language::query()));
        window.navigate(page).map_err(|err| err.to_string())?;
    }
    Ok(())
}

/// Shown by macOS where it lists windows, not in the window itself.
fn window_title(name: &str) -> String {
    format!("Deskweave · {name}")
}

#[tauri::command]
fn load_layout(window: WebviewWindow) -> Result<Option<serde_json::Value>, String> {
    layout::load(&dirs_of(&window)?.root)
}

/// Runs on the main thread on purpose: async commands could save an older layout last.
#[tauri::command]
fn save_layout(window: WebviewWindow, layout: serde_json::Value) -> Result<(), String> {
    layout::save(&dirs_of(&window)?.root, &layout)
}

/// Shows a running terminal, or a new one if `terminal` is missing or has ended.
#[tauri::command(async)]
fn open_terminal(
    window: WebviewWindow,
    views: State<'_, Views>,
    histories: State<'_, Histories>,
    terminal: Option<String>,
    cols: u16,
    rows: u16,
    on_event: Channel<String>,
) -> Result<OpenedTerminal, String> {
    let space = space_of(&window)?;
    let asked = terminal.unwrap_or_default();
    let (herdr, asked) = herdr_of(&window, &asked)?;
    let pane = {
        let starting = if herdr.is_far() {
            &views.starting_far
        } else {
            &views.starting
        };
        let _starting = starting.lock().unwrap();
        herdr.ensure_server()?;
        match herdr.panes()?.into_iter().find(|pane| pane == asked) {
            Some(pane) => pane,
            None => {
                let pane = herdr.create_pane()?;
                // Herdr counts from the start again after a restart, and an old name would be wrong.
                if let Ok(store) = histories.of(space) {
                    let _ = store.rename(&format!("terminal:{}", herdr.name(&pane)), "");
                }
                pane
            }
        }
    };
    let controller = herdr.control(&pane, cols, rows, move |line| {
        let _ = on_event.send(line);
    })?;
    let view = views.next_id.fetch_add(1, Ordering::Relaxed);
    let terminal = herdr.name(&pane);
    views.open.lock().unwrap().insert(
        view,
        View {
            space,
            pane: terminal.clone(),
            controller,
        },
    );
    Ok(OpenedTerminal { view, terminal })
}

/// Runs on the main thread on purpose: async commands could reorder keystrokes.
#[tauri::command]
fn send_terminal(
    window: WebviewWindow,
    views: State<'_, Views>,
    view: u32,
    command: TerminalCommand,
) -> Result<(), String> {
    views
        .with(&window, view, |view| view.controller.send(&command))?
        .map_err(|err| format!("터미널 전송 실패: {err}"))
}

/// Stops showing a terminal. What runs in it goes on.
#[tauri::command]
fn leave_terminal(window: WebviewWindow, views: State<'_, Views>, view: u32) -> Result<(), String> {
    views.with(&window, view, |_| ())?;
    views.open.lock().unwrap().remove(&view);
    Ok(())
}

/// Ends a terminal unless a program is running in it. Returns that program's name if so.
#[tauri::command(async)]
fn close_terminal(
    window: WebviewWindow,
    terminal: String,
    force: bool,
) -> Result<Option<String>, String> {
    let (herdr, pane) = herdr_of(&window, &terminal)?;
    if !herdr.panes()?.iter().any(|open| open == pane) {
        return Ok(None);
    }
    if !force {
        if let Some(program) = herdr.running(pane)? {
            return Ok(Some(program));
        }
    }
    herdr.close_pane(pane)?;
    Ok(None)
}

#[tauri::command(async)]
fn list_terminals(window: WebviewWindow) -> Result<Vec<RunningTerminal>, String> {
    let (home, space) = (home_of(&window)?, space_of(&window)?);
    let mut terminals = running_in(&Herdr::new(&home, space)?)?;
    // The other machine can be away, and the terminals here are there all the same.
    if let Some(machine) = Machine::of(&dirs_of(&window)?) {
        let far = Herdr::far(&home, space, &machine).and_then(|herdr| running_in(&herdr));
        terminals.extend(far.unwrap_or_default());
    }
    Ok(terminals)
}

fn running_in(herdr: &Herdr) -> Result<Vec<RunningTerminal>, String> {
    herdr
        .running_panes()?
        .into_iter()
        .map(|pane| {
            Ok(RunningTerminal {
                terminal: herdr.name(&pane),
                program: herdr.running(&pane)?,
            })
        })
        .collect()
}

#[tauri::command(async)]
fn read_history(
    window: WebviewWindow,
    views: State<'_, Views>,
    view: u32,
    lines: u32,
) -> Result<String, String> {
    let pane = views.with(&window, view, |view| view.pane.clone())?;
    let (herdr, pane) = herdr_of(&window, &pane)?;
    herdr.history(pane, lines)
}

/// The folder that the program in a terminal is working in.
#[tauri::command(async)]
fn terminal_folder(window: WebviewWindow, terminal: String) -> Result<String, String> {
    let (herdr, pane) = herdr_of(&window, &terminal)?;
    herdr.folder(pane)
}

/// The calling window's space and the other one, with their folders and settings files in place.
fn prepared_dirs(window: &WebviewWindow, views: &Views) -> Result<(SpaceDirs, SpaceDirs), String> {
    let own = dirs_of(window)?;
    let other = SpaceDirs::new(&home_of(window)?, own.space.other());
    // A terminal that is opening prepares the same files.
    let _starting = views.starting.lock().unwrap();
    own.prepare(&other)
        .and_then(|()| other.prepare(&own))
        .map_err(|err| format!("폴더 준비 실패: {err}"))?;
    Ok((own, other))
}

#[tauri::command(async)]
fn account_status(window: WebviewWindow, views: State<'_, Views>) -> Result<AccountStatus, String> {
    let (own, _) = prepared_dirs(&window, &views)?;
    Ok(accounts::status(&own))
}

#[tauri::command(async)]
fn account_connections(
    window: WebviewWindow,
    views: State<'_, Views>,
) -> Result<Connections, String> {
    let (own, other) = prepared_dirs(&window, &views)?;
    Ok(accounts::connections(&own, &other))
}

#[tauri::command(async)]
fn agent_models(window: WebviewWindow, views: State<'_, Views>) -> Result<Models, String> {
    let (own, _) = prepared_dirs(&window, &views)?;
    Ok(models::models(&own))
}

#[tauri::command(async)]
fn start_login(
    window: WebviewWindow,
    views: State<'_, Views>,
    logins: State<'_, Logins>,
    agent: Agent,
    on_event: Channel<LoginEvent>,
) -> Result<(), String> {
    prepared_dirs(&window, &views)?;
    logins.start(
        &home_of(&window)?,
        space_of(&window)?,
        agent,
        move |event| {
            let _ = on_event.send(event);
        },
    )
}

#[tauri::command(async)]
fn send_login_code(
    window: WebviewWindow,
    logins: State<'_, Logins>,
    agent: Agent,
    code: String,
) -> Result<(), String> {
    logins.send_code(space_of(&window)?, agent, &code)
}

#[tauri::command(async)]
fn cancel_login(
    window: WebviewWindow,
    logins: State<'_, Logins>,
    agent: Agent,
) -> Result<(), String> {
    logins.cancel(space_of(&window)?, agent);
    Ok(())
}

#[tauri::command(async)]
fn logout(window: WebviewWindow, views: State<'_, Views>, agent: Agent) -> Result<(), String> {
    prepared_dirs(&window, &views)?;
    login::logout(&home_of(&window)?, space_of(&window)?, agent)
}

fn dirs_for(app: &AppHandle, label: &str) -> Result<SpaceDirs, String> {
    let space = Space::from_label(label).ok_or("알 수 없는 창입니다.")?;
    let home = app.path().home_dir().map_err(|err| err.to_string())?;
    Ok(SpaceDirs::new(&home, space))
}

#[tauri::command(async)]
fn list_documents(window: WebviewWindow, source: Source) -> Result<Listing, String> {
    let dirs = dirs_of(&window)?;
    documents::list(&dirs, source).map_err(|err| format!("목록을 읽을 수 없습니다: {err}"))
}

#[tauri::command(async)]
fn read_document(window: WebviewWindow, source: Source, path: String) -> Result<String, String> {
    let dirs = dirs_of(&window)?;
    let bytes = documents::read(&dirs, source, &path)
        .map_err(|err| format!("{path}: 파일을 열 수 없습니다: {err}"))?;
    Ok(String::from_utf8_lossy(&bytes).into_owned())
}

/// Serves one folder of the calling window's space under its own URL scheme.
pub fn serve(
    source: Source,
) -> impl Fn(UriSchemeContext<'_, Wry>, http::Request<Vec<u8>>) -> http::Response<Vec<u8>> {
    move |context, request| match dirs_for(context.app_handle(), context.webview_label()) {
        Ok(dirs) => documents::respond(&dirs, source, request.uri().path()),
        Err(message) => http::Response::builder()
            .status(http::StatusCode::FORBIDDEN)
            .body(message.into_bytes())
            .expect("the response has no headers"),
    }
}

pub fn run() {
    let builder = tauri::Builder::default();
    #[cfg(target_os = "macos")]
    let builder = builder.menu(menu::without_close);
    builder
        .register_uri_scheme_protocol("brain", serve(Source::Brain))
        .register_uri_scheme_protocol("artifact", serve(Source::Artifacts))
        .register_uri_scheme_protocol("attached", serve(Source::Attachments))
        .manage(Views::default())
        .manage(Logins::default())
        .manage(drive::Drives::default())
        .manage(attention::Attention::default())
        .invoke_handler(tauri::generate_handler![
            space_info,
            set_language,
            rename_space,
            drive::drive_status,
            drive::drive_connect,
            drive::drive_cancel,
            drive::drive_disconnect,
            drive::drive_list,
            drive::drive_read,
            drive::drive_create,
            drive::drive_update,
            drive::drive_copy,
            preferences::general,
            preferences::save_general,
            preferences::preferences,
            preferences::save_notices,
            preferences::save_runs_per_hour,
            preferences::try_notice,
            login_item::login_item,
            login_item::set_login_item,
            instructions::instructions,
            instructions::save_instructions,
            storage::storage_use,
            storage::storage_clear_cache,
            brain::brain_folder,
            brain::pick_brain_folder,
            brain::check_brain_folder,
            brain::set_brain_folder,
            background::background_work,
            background::background_stop_terminals,
            background::background_stop_engine,
            machine::machine_view,
            machine::machine_save,
            machine::machine_forget,
            machine::machine_retry,
            machine::machine_open_port,
            network::network,
            network::save_network,
            network::network_check,
            load_layout,
            save_layout,
            open_terminal,
            send_terminal,
            leave_terminal,
            close_terminal,
            list_terminals,
            read_history,
            terminal_folder,
            changes::list_projects,
            changes::project_changes,
            changes::file_patch,
            account_status,
            attention::attention,
            account_connections,
            agent_models,
            start_login,
            send_login_code,
            cancel_login,
            logout,
            evoroute::evoroute_start,
            evoroute::evoroute_submit,
            evoroute::evoroute_missions,
            evoroute::evoroute_mission,
            evoroute::evoroute_cancel,
            evoroute::evoroute_attempt,
            evoroute::evoroute_agents,
            evoroute::evoroute_probe,
            evoroute::evoroute_log,
            schedules::schedules,
            schedules::save_schedule,
            schedules::delete_schedule,
            bots::bots,
            bots::bot_save,
            bots::bot_delete,
            bots::bot_pause,
            knowledge::bot_skills,
            knowledge::bot_memory,
            knowledge::bot_memory_save,
            mcp::bot_servers,
            browser::browser_view,
            browser::browser_switch,
            browser::browser_sign_in,
            browser::browser_extension,
            browser::browser_finish,
            browser::browser_forget,
            browser::browser_dismiss,
            workflows::workflow_library,
            workflows::workflow_save,
            workflows::workflow_delete,
            workflows::workflow_levels,
            learn::workflow_proposals,
            learn::workflow_take_proposal,
            workflows::workflow_run,
            workflows::workflow_runs,
            chain::workflow_run_detail,
            chain::workflow_review,
            chain::workflow_resume,
            chain::workflow_pause,
            joined::joined_library,
            joined::joined_save,
            joined::joined_delete,
            joined::joined_start,
            joined::joined_runs,
            joined::joined_run,
            joined::joined_hold,
            joined::joined_retry,
            workflows::workflow_questions,
            workflows::workflow_answer,
            desk::commands::chat_open,
            desk::commands::chat_send,
            attachments::chat_attach,
            attachments::chat_show_file,
            desk::commands::chat_retry,
            desk::commands::chat_hear_again,
            desk::commands::chat_topic,
            desk::commands::chat_side,
            desk::commands::chat_close_side,
            desk::commands::chat_adopt,
            desk::commands::chat_memory,
            desk::commands::chat_forget,
            desk::commands::chat_assistants,
            desk::commands::chat_save_assistants,
            desk::commands::chat_look_again,
            desk::commands::task_retry,
            desk::commands::task_cancel,
            desk::commands::task_feedback,
            desk::commands::task_changes,
            desk::commands::task_patch,
            golden::golden,
            golden::golden_save,
            golden::golden_start,
            golden::golden_stop,
            golden::golden_runs,
            golden::golden_run,
            golden::golden_mark,
            golden::golden_judge_again,
            history::past_works,
            history::bot_records,
            history::past_work,
            history::work_listing,
            history::work_rename,
            history::work_hide,
            history::work_show,
            review::task_versions,
            review::task_note_add,
            review::task_note_remove,
            list_documents,
            read_document,
            sync::sync_status,
            sync::connect_sync,
            sync::run_sync,
            sync::disconnect_sync,
            links::open_link,
            desk::publish::task_publish_place,
            desk::publish::task_publish,
            desk::publish::task_pull,
            desk::publish::task_fix_checks,
            pulls::publish_connect,
            pulls::publish_disconnect,
            github::github_inbox,
            github::github_connect,
            github::github_disconnect,
            slack::slack_settings,
            slack::slack_connect,
            slack::slack_disconnect,
            slack::slack_enable,
            slack::slack_invited_channels,
            slack::slack_set_channels,
            slack::slack_posters,
            slack::slack_set_agent,
            slack::slack_remove_agent,
            slack::slack_connect_sender,
            slack::slack_disconnect_sender,
            slack::slack_send,
            slack::slack_decide,
            slack::slack_messages,
            slack::slack_replies,
            kakao::kakao_view,
            kakao::kakao_enable,
            kakao::kakao_set_all,
            kakao::kakao_set_room,
            kakao::kakao_open,
            kakao::kakao_read,
            kakao::kakao_forget,
            kakao::kakao_decide,
            device::device_view,
            device::device_start,
            device::device_stop,
            device::device_picture,
            device::device_touch,
            device::device_key,
            device::device_text,
        ])
        .plugin(tauri_plugin_dialog::init())
        // Puts each window back where it was, at the size it had. The sizes below are for the first start.
        .plugin(
            tauri_plugin_window_state::Builder::default()
                .with_state_flags(
                    StateFlags::SIZE
                        | StateFlags::POSITION
                        | StateFlags::MAXIMIZED
                        | StateFlags::FULLSCREEN,
                )
                .build(),
        )
        .setup(|app| {
            // Before the windows, whose pages ask for the conversation at once.
            app.manage(Desks::open(app.handle())?);
            let links = slack::Links::open(app.handle(), &app.state::<Desks>())?;
            app.manage(links);
            let kakao = kakao::Kakao::open(app.handle(), &app.state::<Desks>())?;
            app.manage(kakao);
            app.manage(Device::open(app.handle())?);
            app.manage(Histories::open(app.handle())?);
            let home = app.path().home_dir()?;
            network::load(&home);
            machine::watch(&home);
            language::start(General::of(&home).language);
            app.manage(Browsers::open(&home));
            for (index, space) in Space::ALL.into_iter().enumerate() {
                let offset = 60.0 * index as f64;
                let window = WebviewWindowBuilder::new(
                    app,
                    space.id(),
                    WebviewUrl::App(language::page().into()),
                )
                .title(window_title(&SpaceDirs::new(&home, space).name()))
                .inner_size(1200.0, 760.0)
                // Tauri's own file drop handling would swallow the drags that move panes.
                .disable_drag_drop_handler()
                .position(80.0 + offset, 80.0 + offset);
                // The page's header takes the place of the title bar and leaves room for its buttons.
                #[cfg(target_os = "macos")]
                let window = window
                    // For the looks that let the desktop through, see src/looks.ts.
                    .transparent(true)
                    .title_bar_style(tauri::TitleBarStyle::Overlay)
                    .hidden_title(true)
                    .traffic_light_position(tauri::LogicalPosition::new(14.0, 20.0));
                window.build()?;
                let home = home.clone();
                std::thread::spawn(move || {
                    if let Err(err) = schedules::resume(&home, space) {
                        eprintln!(
                            "{} 창의 예약 실행을 시작하지 못했습니다: {err}",
                            space.title()
                        );
                    }
                });
            }
            golden::watch(&home);
            joined::watch(home);
            attention::start(app.handle())?;
            history::start(app.handle())?;
            Ok(())
        })
        .on_window_event(|window, event| {
            if let (WindowEvent::Focused(true), Some(space)) =
                (event, Space::from_label(window.label()))
            {
                window.state::<Browsers>().returned(space);
            }
            if let (WindowEvent::Destroyed, Some(space)) =
                (event, Space::from_label(window.label()))
            {
                let views = window.state::<Views>();
                views
                    .open
                    .lock()
                    .unwrap()
                    .retain(|_, view| view.space != space);
                window.state::<Logins>().cancel_all(space);
            }
        })
        .build(tauri::generate_context!())
        .expect("failed to run Deskweave")
        .run(|app, event| {
            if let RunEvent::Exit = event {
                app.state::<Device>().leave();
                app.state::<Browsers>().leave();
                if let Ok(home) = app.path().home_dir() {
                    machine::leave(&home);
                }
            }
        });
}
