//! Reads and writes in KakaoTalk like a person at the device would, one step after a look at the
//! screen. The button that sends is pressed at most once.

use super::phone::Phone;
use super::screen::{Element, Room};
use crate::slack::Failed;

/// So many looks at a screen that should change.
const LOOKS: usize = 12;
/// So many looks before a room counts as still open. Another press too early would leave KakaoTalk.
const LOOKS_AT_CLOSING: usize = 5;
/// The first press may only put the keyboard away.
const MOST_BACKS: usize = 3;
/// KakaoTalk may shorten a long message in the conversation.
const SURE_CHARS: usize = 100;

fn look(phone: &mut dyn Phone) -> Result<Element, String> {
    let screen = phone.screen()?;
    match screen.is_kakao() {
        true => Ok(screen),
        false => Err("가상 기기에 카카오톡 화면이 보이지 않습니다. 화면이 잠겼거나 다른 앱이 열려 있을 수 있습니다.".into()),
    }
}

/// The rooms at the top of the list, and whether one is open beside it. Opens none of them, so
/// nothing gets marked as read.
pub fn rooms(phone: &mut dyn Phone) -> Result<(Vec<Room>, bool), String> {
    let screen = look(phone)?;
    let rooms = screen.rooms();
    match rooms.is_empty() {
        true => Err("카카오톡에서 채팅 목록을 열어 두어야 읽을 수 있습니다.".into()),
        false => Ok((rooms, screen.conversation().is_some())),
    }
}

/// Looks until `found` finds something.
fn wait<T>(
    phone: &mut dyn Phone,
    looks: usize,
    found: impl Fn(&Element) -> Option<T>,
) -> Result<Option<T>, String> {
    for _ in 0..looks {
        if let Some(found) = found(&look(phone)?) {
            return Ok(Some(found));
        }
        phone.rest();
    }
    Ok(None)
}

/// Opens a room, which marks its messages as read.
fn open(phone: &mut dyn Phone, name: &str) -> Result<(), String> {
    let (rooms, _) = rooms(phone)?;
    let mut same = rooms.iter().filter(|room| room.name == name);
    let room = same
        .next()
        .ok_or("채팅 목록 위쪽에 이 방이 없습니다. 방을 위에 고정하면 찾을 수 있습니다.")?;
    if same.next().is_some() {
        return Err("이름이 같은 방이 둘 이상이라 어느 방인지 알 수 없습니다.".into());
    }
    phone.tap(room.at.0, room.at.1)?;
    let is_open = |screen: &Element| {
        let conversation = screen.conversation()?;
        (conversation.title == name && conversation.input().is_some()).then_some(())
    };
    wait(phone, LOOKS, is_open)?
        .ok_or("방을 열었지만 제목이 고른 방과 같은지 확인하지 못했습니다.".into())
}

/// What is in view in a room. Marks its messages as read.
pub fn read(phone: &mut dyn Phone, name: &str) -> Result<Vec<String>, String> {
    let shown = |screen: &Element| {
        let conversation = screen.conversation().filter(|it| it.title == name)?;
        let bubbles = conversation.bubbles();
        let messages: Vec<String> = bubbles.iter().map(|parts| parts.join("\n")).collect();
        Some(messages).filter(|messages| !messages.is_empty())
    };
    let messages = open(phone, name).and_then(|()| wait(phone, LOOKS, shown));
    leave(phone);
    Ok(messages?.unwrap_or_default())
}

/// Closes the room that is open, which would mark everything that comes in as read. Presses only
/// while a room is seen to be open. One that stays open is noticed at the next look at the list.
fn leave(phone: &mut dyn Phone) {
    let closed = |screen: &Element| screen.conversation().is_none().then_some(());
    for _ in 0..MOST_BACKS {
        match look(phone) {
            Ok(screen) if screen.conversation().is_some() => {}
            _ => return,
        }
        if phone.back().is_err() || !matches!(wait(phone, LOOKS_AT_CLOSING, closed), Ok(None)) {
            return;
        }
    }
}

/// Nothing is sent unless the room, and then exactly this text in it, was seen right before.
pub fn send(phone: &mut dyn Phone, name: &str, text: &str) -> Result<(), Failed> {
    let sent = press(phone, name, text);
    leave(phone);
    sent
}

fn press(phone: &mut dyn Phone, name: &str, text: &str) -> Result<(), Failed> {
    let button = write(phone, name, text).map_err(Failed::NotSent)?;
    let unknown = |reason: String| {
        Failed::Unknown(format!(
            "전송을 눌렀지만 올라갔는지 확인하지 못했습니다. {reason}"
        ))
    };
    phone.tap(button.0, button.1).map_err(unknown)?;
    let sent = |screen: &Element| {
        let conversation = screen.conversation().filter(|it| it.title == name)?;
        let bubbles = conversation.bubbles();
        // Somebody else may have written in the meantime.
        let mut last = bubbles.iter().rev().take(3).flatten();
        let there = last.any(|part| is_shown_as(text, part));
        (conversation.send_button().is_none() && there).then_some(())
    };
    wait(phone, LOOKS, sent)
        .map_err(unknown)?
        .ok_or_else(|| unknown("카카오톡에서 방을 확인해 주세요.".into()))
}

/// Writes the text into the room's field, and returns where to press to send it.
fn write(phone: &mut dyn Phone, name: &str, text: &str) -> Result<(i64, i64), String> {
    open(phone, name)?;
    let screen = look(phone)?;
    let conversation = screen.conversation().ok_or("열린 방이 닫혔습니다.")?;
    if conversation.send_button().is_some() {
        return Err("이 방의 입력칸에 쓰던 글이 있어 보내지 않았습니다.".into());
    }
    let (_, at) = conversation.input().ok_or("입력칸이 없습니다.")?;
    phone.tap(at.0, at.1)?;
    let written = phone.fill(text).and_then(|()| {
        let ready = |screen: &Element| {
            let conversation = screen.conversation().filter(|it| it.title == name)?;
            let (written, _) = conversation.input()?;
            conversation.send_button().filter(|_| written == text)
        };
        wait(phone, LOOKS, ready)
    });
    if let Ok(Some(button)) = written {
        return Ok(button);
    }
    // Only its own words, and only from the field that it wrote them into.
    let still_there = look(phone).is_ok_and(|screen| {
        let conversation = screen.conversation();
        conversation.is_some_and(|it| it.title == name)
    });
    if still_there {
        let _ = phone.fill("");
    }
    written?;
    Err("입력칸의 글이 보낼 글과 같은지 확인하지 못해 보내지 않았습니다.".into())
}

/// Whether KakaoTalk shows `text` as `message`, which it may cut.
pub fn is_shown_as(text: &str, message: &str) -> bool {
    let plain = |text: &str| text.split_whitespace().collect::<Vec<_>>().join(" ");
    let (text, message) = (plain(text), plain(message));
    let start: String = message.chars().take(SURE_CHARS).collect();
    message == text || (start.chars().count() == SURE_CHARS && text.starts_with(&start))
}
