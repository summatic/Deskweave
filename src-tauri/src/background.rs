//! What goes on after the app is closed: a window's terminals and its Evoroute. Here the user ends it.

use std::path::Path;

use serde::Serialize;
use tauri::{Manager, WebviewWindow};

use crate::attention::Turn;
use crate::evoroute::{Evoroute, Status};
use crate::herdr::Herdr;
use crate::runs::runs;
use crate::schedules;
use crate::space::Space;

#[derive(Debug, PartialEq, Serialize)]
pub struct Background {
    pub terminals: usize,
    /// The programs that run in them.
    pub programs: Vec<String>,
    pub engine: bool,
    /// How many of its runs are being worked on.
    pub working: usize,
    /// Whether a schedule waits, which only starts while Evoroute runs.
    pub scheduled: bool,
}

pub fn background(home: &Path, space: Space) -> Result<Background, String> {
    let herdr = Herdr::new(home, space)?;
    let panes = herdr.running_panes()?;
    let programs = panes
        .iter()
        // One that ended just now has no program.
        .filter_map(|pane| herdr.running(pane).ok().flatten())
        .collect();
    let status = Evoroute::new(home, space)?.status();
    let items = runs(home, space)?;
    Ok(Background {
        terminals: panes.len(),
        programs,
        engine: !matches!(status, Status::Stopped { .. }),
        working: items.iter().filter(|it| it.turn == Turn::Working).count(),
        scheduled: schedules::waits(home, space),
    })
}

/// Ends the terminals with the programs in them.
pub fn stop_terminals(home: &Path, space: Space) -> Result<(), String> {
    let herdr = Herdr::new(home, space)?;
    for pane in herdr.running_panes()? {
        herdr.close_pane(&pane)?;
    }
    herdr.stop_server()
}

/// Ends Evoroute, unless it would tear an agent out of its work.
pub fn stop_engine(home: &Path, space: Space) -> Result<(), String> {
    let working = runs(home, space)?
        .iter()
        .filter(|it| it.turn == Turn::Working)
        .count();
    if working > 0 {
        return Err(format!(
            "진행 중인 작업이 {working}개 있습니다. 끝나기를 기다리거나 취소한 뒤 다시 해 주세요."
        ));
    }
    Evoroute::new(home, space)?.stop()
}

fn place(window: &WebviewWindow) -> Result<(std::path::PathBuf, Space), String> {
    let space = Space::from_label(window.label()).ok_or("알 수 없는 창입니다.")?;
    let home = window.path().home_dir().map_err(|err| err.to_string())?;
    Ok((home, space))
}

#[tauri::command(async)]
pub fn background_work(window: WebviewWindow) -> Result<Background, String> {
    let (home, space) = place(&window)?;
    background(&home, space)
}

#[tauri::command(async)]
pub fn background_stop_terminals(window: WebviewWindow) -> Result<Background, String> {
    let (home, space) = place(&window)?;
    stop_terminals(&home, space)?;
    background(&home, space)
}

#[tauri::command(async)]
pub fn background_stop_engine(window: WebviewWindow) -> Result<Background, String> {
    let (home, space) = place(&window)?;
    stop_engine(&home, space)?;
    background(&home, space)
}
