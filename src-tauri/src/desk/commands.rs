//! The desks of both windows, and what the page can ask of them.

use std::collections::HashMap;
use std::sync::Arc;

use tauri::{AppHandle, Emitter, EventTarget, Manager, State, WebviewWindow};

use super::{Chat, Desk, Memory, News};
use crate::changes::{Changed, Patch};
use crate::core::talk::Turn;
use crate::core::task::Action;
use crate::kakao;
use crate::records::Store;
use crate::slack::Links;
use crate::space::{Space, SpaceDirs};
use crate::workflows::Assistants;

/// Both windows' desks. Opened once, when the app starts.
pub struct Desks(HashMap<Space, Result<(Desk, Arc<Store>), String>>);

impl Desks {
    /// Records that cannot be read keep one window's chat closed, and nothing else.
    pub fn open(app: &AppHandle) -> Result<Self, String> {
        let home = app.path().home_dir().map_err(|err| err.to_string())?;
        let open = |space: Space| {
            let dirs = SpaceDirs::new(&home, space);
            dirs.prepare(&SpaceDirs::new(&home, space.other()))
                .map_err(|err| format!("폴더 준비 실패: {err}"))?;
            let records = Arc::new(Store::open(&dirs)?);
            let app = app.clone();
            let desk = Desk::open(&home, space, records.clone(), move || {
                let window = EventTarget::webview_window(space.id());
                let _ = app.emit_to(window, "chat-changed", ());
                // The secretary may have written to somebody.
                if let Some(links) = app.try_state::<Links>() {
                    links.wake(space);
                }
            })?;
            Ok((desk, records))
        };
        let desks = Space::ALL.into_iter().map(|space| (space, open(space)));
        Ok(Self(desks.collect()))
    }

    /// Nothing if the space's records are closed. Its chat says so already.
    pub fn news(&self, space: Space) -> Result<News, String> {
        match self.0.get(&space) {
            Some(Ok((desk, _))) => desk.news(),
            _ => Ok(News::default()),
        }
    }

    /// Where a space's secretary looks for what came in on KakaoTalk.
    pub fn rooms(&self, space: Space) -> Result<Arc<kakao::Seen>, String> {
        let (desk, _) = self.0[&space].as_ref().map_err(Clone::clone)?;
        Ok(desk.rooms())
    }

    /// An agent in a channel answered the secretary.
    pub fn hear(&self, space: Space, send: &str, ts: &str, text: &str) -> Result<(), String> {
        let (desk, _) = self.0[&space].as_ref().map_err(Clone::clone)?;
        desk.hear(send, ts, text)
    }

    /// The records of a space, or why they are closed.
    pub fn store(&self, space: Space) -> Result<Arc<Store>, String> {
        let (_, store) = self.0[&space].as_ref().map_err(Clone::clone)?;
        Ok(store.clone())
    }

    /// Has to follow every change of a space's records that its desk did not make.
    pub fn announce(&self, space: Space) {
        if let Ok((desk, _)) = &self.0[&space] {
            desk.announce();
        }
    }

    pub(crate) fn of(&self, window: &WebviewWindow) -> Result<&Desk, String> {
        Space::from_label(window.label())
            .and_then(|space| self.0.get(&space))
            .ok_or("알 수 없는 창입니다.")?
            .as_ref()
            .map(|(desk, _)| desk)
            .map_err(Clone::clone)
    }
}

#[tauri::command(async)]
pub fn chat_open(window: WebviewWindow, desks: State<'_, Desks>) -> Result<Chat, String> {
    desks.of(&window)?.chat()
}

#[tauri::command(async)]
pub fn chat_send(
    window: WebviewWindow,
    desks: State<'_, Desks>,
    request_id: String,
    text: String,
    side: Option<String>,
) -> Result<Turn, String> {
    desks
        .of(&window)?
        .say_in(side.as_deref(), &request_id, &text)
}

#[tauri::command(async)]
pub fn chat_topic(window: WebviewWindow, desks: State<'_, Desks>) -> Result<(), String> {
    desks.of(&window)?.begin_topic()
}

#[tauri::command(async)]
pub fn chat_side(
    window: WebviewWindow,
    desks: State<'_, Desks>,
    request_id: String,
    text: String,
) -> Result<Turn, String> {
    desks.of(&window)?.begin_side(&request_id, &text)
}

#[tauri::command(async)]
pub fn chat_close_side(
    window: WebviewWindow,
    desks: State<'_, Desks>,
    side: String,
) -> Result<(), String> {
    desks.of(&window)?.close_side(&side)
}

#[tauri::command(async)]
pub fn chat_adopt(
    window: WebviewWindow,
    desks: State<'_, Desks>,
    side: String,
    request_id: String,
    text: String,
) -> Result<Turn, String> {
    desks.of(&window)?.adopt(&side, &request_id, &text)
}

#[tauri::command(async)]
pub fn chat_memory(
    window: WebviewWindow,
    desks: State<'_, Desks>,
    side: Option<String>,
) -> Result<Memory, String> {
    desks.of(&window)?.memory(side.as_deref())
}

#[tauri::command(async)]
pub fn chat_forget(
    window: WebviewWindow,
    desks: State<'_, Desks>,
    side: Option<String>,
    note: String,
) -> Result<(), String> {
    desks.of(&window)?.forget(side.as_deref(), &note)
}

#[tauri::command(async)]
pub fn chat_retry(
    window: WebviewWindow,
    desks: State<'_, Desks>,
    turn: String,
) -> Result<(), String> {
    desks.of(&window)?.say_again(&turn)
}

/// Lets the secretary read an agent's answer once more.
#[tauri::command(async)]
pub fn chat_hear_again(
    window: WebviewWindow,
    desks: State<'_, Desks>,
    answer: String,
) -> Result<(), String> {
    desks.of(&window)?.hear_again(&answer)
}

#[tauri::command(async)]
pub fn chat_assistants(
    window: WebviewWindow,
    desks: State<'_, Desks>,
) -> Result<Assistants, String> {
    desks.of(&window)?.assistants()
}

#[tauri::command(async)]
pub fn chat_save_assistants(
    window: WebviewWindow,
    desks: State<'_, Desks>,
    assistants: Assistants,
) -> Result<(), String> {
    desks.of(&window)?.save_assistants(&assistants)
}

/// Looks right now whether something that waits can go on.
#[tauri::command(async)]
pub fn chat_look_again(window: WebviewWindow, desks: State<'_, Desks>) -> Result<(), String> {
    desks.of(&window)?.look_again();
    Ok(())
}

#[tauri::command(async)]
pub fn task_retry(
    window: WebviewWindow,
    desks: State<'_, Desks>,
    task: String,
) -> Result<(), String> {
    desks.of(&window)?.retry(&task)
}

#[tauri::command(async)]
pub fn task_cancel(
    window: WebviewWindow,
    desks: State<'_, Desks>,
    task: String,
) -> Result<(), String> {
    desks.of(&window)?.cancel(&task)
}

#[tauri::command(async)]
pub fn task_changes(
    window: WebviewWindow,
    desks: State<'_, Desks>,
    task: String,
) -> Result<Changed, String> {
    desks.of(&window)?.changes(&task)
}

#[tauri::command(async)]
pub fn task_patch(
    window: WebviewWindow,
    desks: State<'_, Desks>,
    task: String,
    path: String,
    old_path: Option<String>,
) -> Result<Patch, String> {
    desks.of(&window)?.patch(&task, &path, old_path.as_deref())
}

#[tauri::command(async)]
pub fn task_feedback(
    window: WebviewWindow,
    desks: State<'_, Desks>,
    task: String,
    action: Action,
    comment: String,
) -> Result<(), String> {
    desks.of(&window)?.remark(&task, action, &comment)
}
