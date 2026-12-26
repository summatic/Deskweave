//! What the user chose in the settings and the core acts on. The page keeps what only it shows, such
//! as the theme. No agent can write these files, see `Guard`.

use std::fs;
use std::path::{Path, PathBuf};

use serde::{de::DeserializeOwned, Deserialize, Serialize};
use tauri::{Manager, WebviewWindow};

use crate::attention::Turn;
use crate::language::{self, Language};
use crate::notify::{self, Notice};
use crate::space::{replace_file, Space, SpaceDirs};

/// The same for both windows.
#[derive(Clone, Debug, Default, Deserialize, PartialEq, Serialize)]
#[serde(default)]
pub struct General {
    pub language: Language,
    pub awake: KeepAwake,
}

/// When the Mac must not fall asleep by itself.
#[derive(Clone, Copy, Debug, Default, Deserialize, PartialEq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum KeepAwake {
    Off,
    /// While an agent works.
    #[default]
    Working,
    /// Also while a schedule waits for its time.
    Scheduled,
}

/// One window's.
#[derive(Clone, Debug, Deserialize, PartialEq, Serialize)]
#[serde(default)]
pub struct Preferences {
    pub notices: Notices,
    /// How much work Evoroute takes in an hour. Counts from its next start.
    pub runs_per_hour: u16,
}

impl Default for Preferences {
    fn default() -> Self {
        Self {
            notices: Notices::default(),
            runs_per_hour: 60,
        }
    }
}

/// Which notifications macOS shows.
#[derive(Clone, Debug, Deserialize, PartialEq, Serialize)]
#[serde(default)]
pub struct Notices {
    pub answer: bool,
    pub done: bool,
    /// Work that could not start, or waits for the plan to start over.
    pub stuck: bool,
    pub sound: bool,
    pub quiet: Option<Quiet>,
}

impl Default for Notices {
    fn default() -> Self {
        Self {
            answer: true,
            done: true,
            stuck: true,
            sound: true,
            quiet: None,
        }
    }
}

/// Every day, in minutes since midnight. It goes past midnight if `to` is the earlier one.
#[derive(Clone, Debug, Deserialize, PartialEq, Serialize)]
pub struct Quiet {
    pub from: u16,
    pub to: u16,
}

impl Quiet {
    fn covers(&self, minute: u16) -> bool {
        if self.from <= self.to {
            (self.from..self.to).contains(&minute)
        } else {
            minute >= self.from || minute < self.to
        }
    }
}

impl Notices {
    pub fn allows(&self, turn: Turn, minute: u16) -> bool {
        let wanted = match turn {
            Turn::Answer => self.answer,
            Turn::NotStarted | Turn::Waiting => self.stuck,
            Turn::Done | Turn::Working => self.done,
        };
        wanted && !self.quiet.as_ref().is_some_and(|it| it.covers(minute))
    }
}

impl General {
    /// A file that cannot be read counts as missing, because the app has to go on without asking.
    pub fn of(home: &Path) -> Self {
        read(&general_file(home)).unwrap_or_default()
    }

    pub fn save(&self, home: &Path) -> Result<(), String> {
        write(&general_file(home), self)
    }
}

impl Preferences {
    pub fn of(dirs: &SpaceDirs) -> Self {
        read(&file(dirs)).unwrap_or_default()
    }

    pub fn save(&self, dirs: &SpaceDirs) -> Result<(), String> {
        if !(1..=1000).contains(&self.runs_per_hour) {
            return Err("시간당 작업 수는 1에서 1000 사이로 정해 주세요.".into());
        }
        let quiet = self.notices.quiet.as_ref();
        if quiet.is_some_and(|it| it.from >= 24 * 60 || it.to >= 24 * 60) {
            return Err("시각이 올바르지 않습니다.".into());
        }
        write(&file(dirs), self)
    }
}

fn general_file(home: &Path) -> PathBuf {
    home.join("Deskweave").join("settings").join("app.json")
}

fn file(dirs: &SpaceDirs) -> PathBuf {
    dirs.settings.join("preferences.json")
}

fn read<T: DeserializeOwned>(path: &Path) -> Option<T> {
    let bytes = fs::read(path).ok()?;
    serde_json::from_slice(&bytes)
        .inspect_err(|err| eprintln!("{}: {err}", path.display()))
        .ok()
}

fn write(path: &Path, value: &impl Serialize) -> Result<(), String> {
    let json = serde_json::to_vec_pretty(value).map_err(|err| err.to_string())?;
    fs::create_dir_all(path.parent().expect("the file is in a folder"))
        .and_then(|()| replace_file(path, &json))
        .map_err(|err| format!("설정을 저장하지 못했습니다: {err}"))
}

/// Now, in the Mac's time zone.
pub fn minute_of_day() -> u16 {
    // SAFETY: both calls only write to the values that they are given.
    let local = unsafe {
        let now = libc::time(std::ptr::null_mut());
        let mut local: libc::tm = std::mem::zeroed();
        libc::localtime_r(&now, &mut local);
        local
    };
    (local.tm_hour * 60 + local.tm_min) as u16
}

fn home_of(window: &WebviewWindow) -> Result<PathBuf, String> {
    window.path().home_dir().map_err(|err| err.to_string())
}

fn dirs_of(window: &WebviewWindow) -> Result<SpaceDirs, String> {
    let space = Space::from_label(window.label()).ok_or("알 수 없는 창입니다.")?;
    Ok(SpaceDirs::new(&home_of(window)?, space))
}

#[tauri::command(async)]
pub fn general(window: WebviewWindow) -> Result<General, String> {
    Ok(General::of(&home_of(&window)?))
}

/// Runs on the main thread on purpose, like the two below: async commands could save an older choice last.
#[tauri::command]
pub fn save_general(window: WebviewWindow, general: General) -> Result<(), String> {
    general.save(&home_of(&window)?)
}

#[tauri::command(async)]
pub fn preferences(window: WebviewWindow) -> Result<Preferences, String> {
    Ok(Preferences::of(&dirs_of(&window)?))
}

#[tauri::command]
pub fn save_notices(window: WebviewWindow, notices: Notices) -> Result<(), String> {
    let dirs = dirs_of(&window)?;
    Preferences {
        notices,
        ..Preferences::of(&dirs)
    }
    .save(&dirs)
}

#[tauri::command]
pub fn save_runs_per_hour(window: WebviewWindow, runs: u16) -> Result<(), String> {
    let dirs = dirs_of(&window)?;
    Preferences {
        runs_per_hour: runs,
        ..Preferences::of(&dirs)
    }
    .save(&dirs)
}

/// Shows one now, whatever is chosen, so that the user can see whether macOS lets it through.
#[tauri::command(async)]
pub fn try_notice(window: WebviewWindow) -> Result<(), String> {
    let dirs = dirs_of(&window)?;
    notify::show(&Notice {
        space: dirs.space,
        id: format!("try:{}", crate::attention::now()),
        title: language::say("Deskweave · 시험 알림", &[]),
        body: language::say("{0} 창", &[&dirs.name()]),
        sound: Preferences::of(&dirs).notices.sound,
    });
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn quiet_hours_can_go_past_midnight() {
        let night = Quiet {
            from: 1320,
            to: 420,
        };
        let covered = [1319, 1320, 0, 419, 420].map(|minute| night.covers(minute));
        assert_eq!(covered, [false, true, true, true, false]);
        let lunch = Quiet { from: 720, to: 780 };
        assert_eq!(
            [719, 720, 780].map(|it| lunch.covers(it)),
            [false, true, false]
        );
    }

    #[test]
    fn only_the_chosen_kinds_are_shown() {
        let notices = Notices {
            done: false,
            quiet: Some(Quiet { from: 0, to: 60 }),
            ..Notices::default()
        };
        assert!(notices.allows(Turn::Answer, 60));
        assert!(notices.allows(Turn::Waiting, 60));
        assert!(!notices.allows(Turn::Done, 60));
        assert!(!notices.allows(Turn::Answer, 59));
    }

    #[test]
    fn each_window_keeps_its_own_and_a_broken_file_counts_as_none() {
        let home = std::env::temp_dir().join(format!("dw-preferences-{}", std::process::id()));
        let [personal, work] = Space::ALL.map(|space| SpaceDirs::new(&home, space));
        let mut wanted = Preferences::default();
        wanted.notices.sound = false;
        wanted.save(&work).unwrap();
        assert_eq!(Preferences::of(&work), wanted);
        assert_eq!(Preferences::of(&personal), Preferences::default());
        // Written by an earlier version, without the newer choices.
        fs::write(file(&work), r#"{"runs_per_hour":5}"#).unwrap();
        assert_eq!(Preferences::of(&work).runs_per_hour, 5);
        assert!(Preferences::of(&work).notices.answer);
        fs::write(file(&work), "{").unwrap();
        assert_eq!(Preferences::of(&work), Preferences::default());
        wanted.runs_per_hour = 0;
        assert!(wanted.save(&work).is_err());
        fs::remove_dir_all(&home).unwrap();
    }
}
