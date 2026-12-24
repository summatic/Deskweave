//! Looks once at KakaoTalk in the real virtual device. Opens no room, and prints counts only, so
//! that no name or message ends up in a log.
//!
//! cargo run --example kakao_look

use std::path::PathBuf;

use deskweave_lib::kakao::{Phone, VirtualPhone};
use deskweave_lib::space::{Space, SpaceDirs};

fn main() -> Result<(), String> {
    let home = PathBuf::from(std::env::var_os("HOME").ok_or("HOME is not set")?);
    let mut phone = VirtualPhone::new(&home, &SpaceDirs::new(&home, Space::Personal))?;
    let screen = phone.screen()?;
    let rooms = screen.rooms();
    println!("KakaoTalk in front: {}", screen.is_kakao());
    println!("rooms in view: {}", rooms.len());
    let with_last = rooms.iter().filter(|room| !room.last.is_empty());
    println!("with a last message: {}", with_last.count());
    let unread = rooms.iter().filter(|room| room.count() > 0);
    println!("with unread messages: {}", unread.count());
    println!("a room is open: {}", screen.conversation().is_some());
    Ok(())
}
