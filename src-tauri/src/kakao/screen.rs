//! Finds KakaoTalk's parts on the screen by the names that the app gives them (26.11.1). When a new
//! version names them differently, nothing is found and nothing is pressed.

use serde::{Deserialize, Serialize};

const ID: &str = "com.kakao.talk:id/";

#[derive(Clone, Debug, Default, Deserialize)]
#[serde(default)]
pub struct Element {
    pub identifier: Option<String>,
    pub text: Option<String>,
    pub label: Option<String>,
    pub rect: Rect,
    pub children: Vec<Element>,
}

#[derive(Clone, Copy, Debug, Default, Deserialize)]
#[serde(default)]
pub struct Rect {
    pub x: f64,
    pub y: f64,
    pub width: f64,
    pub height: f64,
}

/// A row of the list of rooms.
#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct Room {
    pub name: String,
    /// The last message, shortened by KakaoTalk.
    pub last: String,
    /// As KakaoTalk writes it.
    pub time: String,
    pub unread: String,
    #[serde(skip)]
    pub at: (i64, i64),
}

impl Room {
    pub fn count(&self) -> u32 {
        let digits = self.unread.chars().filter(char::is_ascii_digit);
        digits.collect::<String>().parse().unwrap_or(0)
    }
}

impl Element {
    fn is(&self, id: &str) -> bool {
        let own = self.identifier.as_deref();
        own.and_then(|own| own.strip_prefix(ID)) == Some(id)
    }

    fn words(&self) -> &str {
        let filled = |text: &'_ Option<String>| text.as_ref().is_some_and(|it| !it.is_empty());
        let text = [&self.text, &self.label].into_iter().find(|it| filled(it));
        text.and_then(|text| text.as_deref()).unwrap_or_default()
    }

    /// Itself and everything in it, from top to bottom.
    fn all(&self) -> Vec<&Element> {
        let inner = self.children.iter().flat_map(Element::all);
        std::iter::once(self).chain(inner).collect()
    }

    fn find(&self, id: &str) -> Option<&Element> {
        self.all().into_iter().find(|element| element.is(id))
    }

    fn words_of(&self, id: &str) -> String {
        self.find(id).map_or("", Element::words).trim().to_string()
    }

    /// The middle. Nothing if it has no size, because a press there would hit something else.
    fn middle(&self) -> Option<(i64, i64)> {
        let Rect {
            x,
            y,
            width,
            height,
        } = self.rect;
        let shown = width >= 1.0 && height >= 1.0;
        shown.then_some(((x + width / 2.0) as i64, (y + height / 2.0) as i64))
    }

    /// Whether KakaoTalk is what the device shows.
    pub fn is_kakao(&self) -> bool {
        let of_kakao = |it: &&Element| {
            it.identifier
                .as_deref()
                .is_some_and(|id| id.starts_with(ID))
        };
        self.all().iter().any(of_kakao)
    }

    /// The rooms in view. Rooms further down are not known.
    pub fn rooms(&self) -> Vec<Room> {
        let Some(list) = self.find("recycler_view") else {
            return Vec::new();
        };
        let is_row = |it: &&Element| it.children.iter().any(|inner| inner.is("layout_content"));
        let room = |row: &Element| {
            let room = Room {
                name: row.words_of("name"),
                last: row.words_of("message"),
                time: row.words_of("time"),
                unread: row.words_of("unread_count"),
                at: row.middle()?,
            };
            // The list of friends has names, but no times.
            (!room.name.is_empty() && !room.time.is_empty()).then_some(room)
        };
        list.all()
            .into_iter()
            .filter(is_row)
            .filter_map(room)
            .collect()
    }

    /// The conversation that is open.
    pub fn conversation(&self) -> Option<Conversation<'_>> {
        let inside = self.find("chat_room_root")?;
        let title = inside.words_of("toolbar_default_title_text");
        (!title.is_empty()).then_some(Conversation { title, inside })
    }
}

pub struct Conversation<'a> {
    pub title: String,
    inside: &'a Element,
}

impl Conversation<'_> {
    /// Everything written in each bubble in view, the newest last. Times are left out.
    pub fn bubbles(&self) -> Vec<Vec<String>> {
        let Some(list) = self.inside.find("chat_log_recycler_list") else {
            return Vec::new();
        };
        let rows = list.all().into_iter().filter(|it| it.is("bubble_root"));
        let words = |row: &Element| {
            let parts = row.all().into_iter().filter(|it| {
                it.children.is_empty() && !it.words().trim().is_empty() && !it.is("chat_info")
            });
            parts.map(|it| it.words().trim().to_string()).collect()
        };
        rows.map(words)
            .filter(|words: &Vec<String>| !words.is_empty())
            .collect()
    }

    pub fn input(&self) -> Option<(&str, (i64, i64))> {
        let input = self.inside.find("message_edit_text")?;
        Some((input.text.as_deref().unwrap_or_default(), input.middle()?))
    }

    /// Only there while something is written. An empty field may show a hint as its text.
    pub fn send_button(&self) -> Option<(i64, i64)> {
        self.inside.find("send_button_layout")?.middle()
    }
}
