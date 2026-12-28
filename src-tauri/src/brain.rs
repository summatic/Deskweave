//! Lets the user choose which folder is a window's second brain. It can be any folder of the home
//! folder that holds only documents, for example one that a notes app already uses.
//!
//! The guard opens that folder to the window's agents and closes it to the other window's. A program
//! keeps the limits that it started with, so everything that agents run in has to start anew.

use std::io;
use std::path::{Path, PathBuf};

use serde::Serialize;
use tauri::{AppHandle, State, WebviewWindow};
use tauri_plugin_dialog::DialogExt;

use crate::agents;
use crate::background::{background, stop_engine, stop_terminals};
use crate::browser::Browsers;
use crate::evoroute::Evoroute;
use crate::schedules;
use crate::space::{Space, SpaceDirs};
use crate::sync::{self, Sync};
use crate::{dirs_of, home_of, space_of, Views};

/// Where apps that sync files keep them. The rest of `~/Library` belongs to programs.
const DOCUMENTS_IN_LIBRARY: [&str; 2] = ["Mobile Documents", "CloudStorage"];

#[derive(Debug, PartialEq, Serialize)]
pub struct Brain {
    pub folder: PathBuf,
    /// Not the folder that the app made.
    pub chosen: bool,
    pub missing: bool,
}

/// What a change would end, in both windows.
#[derive(Debug, PartialEq, Serialize)]
pub struct Change {
    pub folder: PathBuf,
    pub terminals: usize,
    /// The programs that run in them.
    pub programs: Vec<String>,
}

pub fn brain(dirs: &SpaceDirs) -> Brain {
    Brain {
        folder: dirs.brain.clone(),
        chosen: dirs.has_chosen_brain(),
        missing: !dirs.brain.is_dir(),
    }
}

/// The path as the kernel has it, because the guard's rules go by that one. macOS finds a folder under
/// other spellings too, such as Korean in separate letters, which is how its dialogs give it.
fn real_path(path: &Path) -> io::Result<PathBuf> {
    #[cfg(target_os = "macos")]
    {
        use std::os::fd::AsRawFd;
        use std::os::unix::ffi::OsStringExt;
        let folder = std::fs::File::open(path)?;
        let mut buffer = vec![0u8; libc::PATH_MAX as usize];
        // SAFETY: the call writes at most PATH_MAX bytes, with a zero at the end.
        if unsafe { libc::fcntl(folder.as_raw_fd(), libc::F_GETPATH, buffer.as_mut_ptr()) } == -1 {
            return Err(io::Error::last_os_error());
        }
        buffer.truncate(buffer.iter().position(|byte| *byte == 0).unwrap_or(0));
        Ok(std::ffi::OsString::from_vec(buffer).into())
    }
    #[cfg(not(target_os = "macos"))]
    path.canonicalize()
}

/// The folder as it will be kept, or why it cannot be the second brain. `None` stands for the one that
/// the app made.
pub fn check(home: &Path, space: Space, folder: Option<&Path>) -> Result<PathBuf, String> {
    let own = SpaceDirs::new(home, space);
    let Some(folder) = folder else {
        return Ok(own.first_brain());
    };
    let unreadable = |err| format!("폴더를 열 수 없습니다: {err}");
    let folder = real_path(folder).map_err(unreadable)?;
    if !folder.is_dir() {
        return Err("폴더를 골라 주세요.".into());
    }
    let real_home = real_path(home).map_err(unreadable)?;
    if real_path(&own.first_brain()).is_ok_and(|first| first == folder) {
        return Ok(own.first_brain());
    }
    let app = real_home.join("Deskweave");
    if folder.starts_with(&app) {
        return Err("Deskweave가 쓰는 폴더 안은 고를 수 없습니다.".into());
    }
    if real_home.starts_with(&folder) {
        return Err("홈 폴더 전체는 고를 수 없습니다. 문서만 든 폴더를 골라 주세요.".into());
    }
    let Ok(inside) = folder.strip_prefix(&real_home) else {
        return Err("홈 폴더 안에 있는 폴더를 골라 주세요.".into());
    };
    // Agents can write in the second brain, and a file in one of these could run without the guard.
    let parts: Vec<_> = inside.iter().map(|part| part.to_string_lossy()).collect();
    let of_programs = match parts[0].as_ref() {
        "Library" => parts
            .get(1)
            .is_none_or(|part| !DOCUMENTS_IN_LIBRARY.contains(&part.as_ref())),
        first => first == "Applications",
    };
    if of_programs || parts.iter().any(|part| part.starts_with('.')) {
        return Err("프로그램이나 설정이 든 폴더는 고를 수 없습니다.".into());
    }
    let other = SpaceDirs::new(home, space.other()).brain;
    if folder.starts_with(&other) || other.starts_with(&folder) {
        return Err(
            "다른 창의 second brain과 겹치는 폴더입니다. 두 창은 폴더를 함께 쓸 수 없습니다."
                .into(),
        );
    }
    Ok(folder)
}

/// Makes `folder` the space's second brain, and ends what still runs under the old limits in either
/// space. Documents stay where they are.
pub fn change(
    home: &Path,
    space: Space,
    folder: Option<&Path>,
    close_browsers: impl FnOnce(),
) -> Result<(), String> {
    let folder = check(home, space, folder)?;
    let dirs = SpaceDirs::new(home, space);
    if folder == dirs.brain {
        return Ok(());
    }
    let _syncing = sync::lock();
    for space in Space::ALL {
        let working = background(home, space)?.working;
        if working > 0 {
            return Err(format!(
                "진행 중인 작업이 {working}개 있습니다. 끝나기를 기다리거나 취소한 뒤 다시 해 주세요."
            ));
        }
    }
    if agents::answering() {
        return Err("에이전트가 답하고 있습니다. 답이 끝난 뒤 다시 해 주세요.".into());
    }
    let repository = Sync::new(home, space).forget()?;
    let connect_again = || match &repository {
        Some(url) => Sync::new(home, space).begin(url),
        None => Ok(()),
    };
    if let Err(err) = dirs.choose_brain(&folder) {
        connect_again()?;
        return Err(format!("폴더를 저장하지 못했습니다: {err}"));
    }
    let ended = Space::ALL.into_iter().try_for_each(|space| {
        stop_terminals(home, space)?;
        if Evoroute::new(home, space)?.is_far() {
            return Ok(());
        }
        stop_engine(home, space)
    });
    if ended.is_err() {
        // What could not be ended may still reach the new folder.
        dirs.choose_brain(&dirs.brain)
            .map_err(|err| format!("폴더를 되돌리지 못했습니다: {err}"))?;
        connect_again()?;
        return ended;
    }
    close_browsers();
    connect_again()
}

#[tauri::command(async)]
pub fn brain_folder(window: WebviewWindow) -> Result<Brain, String> {
    Ok(brain(&dirs_of(&window)?))
}

/// Asks with the Mac's own dialog. Null if the user closed it.
#[tauri::command(async)]
pub fn pick_brain_folder(app: AppHandle, window: WebviewWindow) -> Result<Option<PathBuf>, String> {
    let picked = app
        .dialog()
        .file()
        .set_parent(&window)
        .set_directory(home_of(&window)?)
        .blocking_pick_folder();
    picked
        .map(|folder| folder.into_path().map_err(|err| err.to_string()))
        .transpose()
}

/// Tells what `set_brain_folder` would do, or why it cannot.
#[tauri::command(async)]
pub fn check_brain_folder(
    window: WebviewWindow,
    folder: Option<PathBuf>,
) -> Result<Change, String> {
    let home = home_of(&window)?;
    let mut change = Change {
        folder: check(&home, space_of(&window)?, folder.as_deref())?,
        terminals: 0,
        programs: Vec::new(),
    };
    for space in Space::ALL {
        let running = background(&home, space)?;
        change.terminals += running.terminals;
        change.programs.extend(running.programs);
    }
    Ok(change)
}

#[tauri::command(async)]
pub(crate) fn set_brain_folder(
    window: WebviewWindow,
    views: State<'_, Views>,
    browsers: State<'_, Browsers>,
    folder: Option<PathBuf>,
) -> Result<Brain, String> {
    let home = home_of(&window)?;
    {
        // No terminal starts with the old limits meanwhile.
        let _starting = views.starting.lock().unwrap();
        change(&home, space_of(&window)?, folder.as_deref(), || {
            browsers.close_readers()
        })?;
    }
    for space in Space::ALL {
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
    Ok(brain(&dirs_of(&window)?))
}
