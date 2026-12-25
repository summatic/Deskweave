//! One read and one send in the user's own room, through the same code as the app. The room's name
//! comes from ROOM. Prints no name and no message.

use std::path::PathBuf;
use std::sync::Arc;

use deskweave_lib::contacts;
use deskweave_lib::desk::{From, Records, Turn, TurnState};
use deskweave_lib::kakao::{Phone, Seen, Service, VirtualPhone, CHANNEL};
use deskweave_lib::records::Store;
use deskweave_lib::secretary::Message;
use deskweave_lib::slack::Decision;
use deskweave_lib::space::{Space, SpaceDirs};

fn main() -> Result<(), String> {
    let home = PathBuf::from(std::env::var_os("HOME").ok_or("no HOME")?);
    let named = |name: &str| std::env::var(name).map_err(|_| format!("no {name}"));
    let words = Words {
        room: named("ROOM")?,
        last: named("LAST")?,
        text: named("TEXT")?,
    };
    let real = SpaceDirs::new(&home, Space::Personal);
    let scratch = std::env::temp_dir().join(format!("kakao-self-{}", std::process::id()));
    let dirs = SpaceDirs::new(&scratch, Space::Personal);
    std::fs::create_dir_all(&dirs.records).map_err(|err| err.to_string())?;
    let result = run(home, words, real, &dirs);
    std::fs::remove_dir_all(&scratch).map_err(|err| err.to_string())?;
    result
}

struct Words {
    room: String,
    /// What the room ends with now, so that no other room is taken for it.
    last: String,
    /// What to send.
    text: String,
}

fn run(home: PathBuf, words: Words, real: SpaceDirs, dirs: &SpaceDirs) -> Result<(), String> {
    let Words { room, last, text } = words;
    let mut phone = VirtualPhone::new(&home, &real)?;
    let rooms = phone.screen()?.rooms();
    let same: Vec<_> = rooms.iter().filter(|it| it.name == room).collect();
    if same.len() != 1 || same[0].last != last {
        return Err(format!(
            "not surely the own room: {} with this name",
            same.len()
        ));
    }
    let store = Arc::new(Store::open(dirs)?);
    let seen = Arc::<Seen>::default();
    let connect = move || VirtualPhone::new(&home, &real).map(|it| Box::new(it) as Box<dyn Phone>);
    let service = Service::new(dirs.settings.clone(), store.clone(), seen.clone(), connect);
    service.enable(true)?;
    service.look()?;
    service.set_room(&room, true)?;
    service.read(&room)?;
    let heard = seen.heard();
    let messages = heard.first().map_or(&[][..], |it| &it.messages);
    println!("messages read: {}", messages.len());
    let first = messages
        .iter()
        .filter(|it| it.text.lines().any(|line| line == last));
    println!("with the last message: {}", first.count());
    let closed = phone.screen()?.conversation().is_none();
    println!("the room was closed after reading: {closed}");

    let turn = |id: &str, from, state| Turn {
        id: id.into(),
        from,
        text: "카톡 시험".into(),
        at: 1,
        state,
        error: None,
        task: None,
        by: None,
        side: None,
        adopted: None,
    };
    store.say("r", turn("c", From::User, TurnState::Waiting))?;
    let answer = turn("a", From::Secretary, TurnState::Done);
    let message = Message {
        to: format!("{CHANNEL}/{room}"),
        text: text.clone(),
        why: None,
    };
    let contacts = contacts::load(&dirs.settings);
    let send = message
        .send("s".into(), &contacts, &answer, "", true)
        .ok_or("no such room")?;
    store.reply("c", &answer, None, &[send.clone()])?;
    let sent = service.decide(&send.id, Decision::Send, &text)?;
    println!("state: {:?}, reason: {:?}", sent.state, sent.reason);
    let screen = phone.screen()?;
    println!(
        "the room was closed after sending: {}",
        screen.conversation().is_none()
    );
    let last = screen.rooms().into_iter().find(|it| it.name == room);
    println!(
        "the list shows it: {}",
        last.is_some_and(|it| it.last == text)
    );
    Ok(())
}
