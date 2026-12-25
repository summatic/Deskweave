//! What was read in KakaoTalk rooms. See `rooms.sql`.

use rusqlite::{params, OptionalExtension, Transaction};
use serde_json::json;

use super::{all, event, now, Failure, Store};
use crate::core::talk::{Heard, Message};

/// So many of the newest messages of a room can be replaced by what is in view in it.
const MOST_IN_VIEW: usize = 100;

/// The list of rooms words some messages in its own way, such as a photo. So many of them in a row do
/// not end the search for what is in view.
const MOST_UNLIKE: usize = 2;

/// The newest messages of all given rooms, more of a room that `words` name, and older ones with one
/// of the words. A message counts as seen on a day of this Mac's own time.
const HEARD: &str = "
WITH mine AS (
  SELECT seq, room, text, time, at,
    row_number() OVER (PARTITION BY room ORDER BY seq DESC) AS back
  FROM room_messages WHERE room IN (SELECT value FROM json_each(?1))
), wanted AS (
  SELECT * FROM (SELECT seq FROM mine ORDER BY seq DESC LIMIT 300)
  UNION SELECT seq FROM mine WHERE back <= 100 AND length(room) > 1 AND instr(?2, room) > 0
  UNION SELECT * FROM (
    SELECT seq FROM mine
    WHERE EXISTS (SELECT 1 FROM json_each(?3) AS word WHERE instr(text, word.value) > 0)
    ORDER BY seq DESC LIMIT 50)
)
SELECT room, substr(text, 1, 1000), time,
  strftime('%Y-%m-%d %H:%M', at / 1000, 'unixepoch', 'localtime') ||
  CASE julianday('now', 'localtime', 'start of day')
    - julianday(at / 1000, 'unixepoch', 'localtime', 'start of day')
    WHEN 0 THEN ' (오늘)' WHEN 1 THEN ' (어제)' ELSE '' END
FROM mine WHERE seq IN wanted ORDER BY room, seq";

/// The words to look for. Korean puts particles at the end of a word, so it also counts without its
/// last letter.
fn sought(words: &str) -> Vec<String> {
    let words = words.split(|c: char| !c.is_alphanumeric());
    let words = words.filter(|word| !["카톡", "카카오"].iter().any(|it| word.contains(it)));
    words
        .flat_map(|word| {
            let letters: Vec<char> = word.chars().collect();
            let short = letters.len().saturating_sub(1);
            [letters.len(), short]
                .into_iter()
                .filter(|length| *length >= 2)
                .map(|length| letters[..length].iter().collect())
                .collect::<Vec<String>>()
        })
        .collect()
}

pub(super) fn heard(
    db: &Transaction,
    rooms: &[String],
    words: &str,
) -> Result<Vec<Heard>, Failure> {
    let given = params![
        json!(rooms).to_string(),
        words,
        json!(sought(words)).to_string()
    ];
    let rows = all(db, HEARD, given, |row| {
        let message = Message {
            text: row.get(1)?,
            time: row.get(2)?,
            seen: row.get(3)?,
        };
        Ok((row.get::<_, String>(0)?, message))
    })?;
    let mut heard: Vec<Heard> = Vec::new();
    for (room, message) in rows {
        match heard.last_mut() {
            Some(last) if last.room == room => last.messages.push(message),
            _ => heard.push(Heard {
                room,
                messages: vec![message],
            }),
        }
    }
    Ok(heard)
}

fn add(db: &Transaction, room: &str, text: &str, time: &str, at: i64) -> Result<(), Failure> {
    db.execute(
        "INSERT INTO room_messages (room, text, time, at) VALUES (?1, ?2, ?3, ?4)",
        params![room, text, time, at],
    )?;
    Ok(())
}

impl Store {
    pub fn last_in_room(&self, room: &str) -> Result<Option<String>, String> {
        self.read(|db| {
            let last = "SELECT text FROM room_messages WHERE room = ?1 ORDER BY seq DESC LIMIT 1";
            Ok(db.query_row(last, [room], |row| row.get(0)).optional()?)
        })
    }

    pub fn add_to_room(&self, room: &str, text: &str, time: &str) -> Result<(), String> {
        self.write(|db| add(db, room, text, time, now()))
    }

    /// Puts what is in view in an open room in place of the newest messages that are also in view.
    /// `same` says whether a text in view is the one that was kept, which may be cut.
    pub fn see_room(
        &self,
        room: &str,
        view: &[String],
        same: impl Fn(&str, &str) -> bool,
    ) -> Result<(), String> {
        self.write(|db| {
            let kept = all(
                db,
                "SELECT seq, text, time, at FROM room_messages WHERE room = ?1
                 ORDER BY seq DESC LIMIT ?2",
                params![room, MOST_IN_VIEW as i64],
                |row| {
                    Ok((
                        row.get::<_, i64>(0)?,
                        row.get::<_, String>(1)?,
                        row.get::<_, String>(2)?,
                        row.get::<_, i64>(3)?,
                    ))
                },
            )?;
            // Both from the newest back.
            let mut rows: Vec<(&str, &str, i64)> = Vec::new();
            let mut at = now();
            let mut left = view.len();
            let mut unlike = 0;
            for (seq, text, time, seen) in &kept {
                let Some(found) = view[..left].iter().rposition(|it| same(it, text)) else {
                    unlike += 1;
                    if unlike > MOST_UNLIKE {
                        break;
                    }
                    continue;
                };
                unlike = 0;
                rows.extend(
                    view[found + 1..left]
                        .iter()
                        .rev()
                        .map(|it| (it.as_str(), "", at)),
                );
                at = *seen;
                rows.push((&view[found], time, at));
                left = found;
                db.execute("DELETE FROM room_messages WHERE seq = ?1", [seq])?;
            }
            rows.extend(view[..left].iter().rev().map(|it| (it.as_str(), "", at)));
            let mut rows = rows.into_iter().rev();
            rows.try_for_each(|(text, time, at)| add(db, room, text, time, at))
        })
    }

    /// Deletes what was read in all rooms, so that the file does not hold it any longer either.
    pub fn forget_rooms(&self) -> Result<(), String> {
        self.lock()
            .pragma_update(None, "secure_delete", true)
            .map_err(Failure::from)?;
        self.write(|db| {
            let count = db.execute("DELETE FROM room_messages", [])?;
            event(
                db,
                "rooms.forgotten",
                None,
                None,
                &json!({ "messages": count }),
            )
        })?;
        let checkpoint = self
            .lock()
            .query_row("PRAGMA wal_checkpoint(TRUNCATE)", [], |_| Ok(()));
        Ok(checkpoint.map_err(Failure::from)?)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_word_is_also_sought_without_its_particle() {
        assert_eq!(
            sought("카톡에서 회의가 언제? 3시"),
            ["회의가", "회의", "언제", "3시"]
        );
    }
}
