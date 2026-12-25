//! Reads what Android writes about one of KakaoTalk's notifications (`cmd notification get`, Android
//! 16). A message is in it as it was written, with its line breaks, so it can contain lines that look
//! like Android's own.

use crate::device::sdk::KAKAO_TALK;

/// The newest message of a room.
#[derive(Debug, PartialEq)]
pub struct Notice {
    pub room: String,
    /// Not in a room for two, which has the name of the other one.
    pub sender: Option<String>,
    /// Android cuts it after 1,024 characters.
    pub text: String,
    /// KakaoTalk's own number of the message.
    pub log: i64,
}

impl Notice {
    /// Nothing for a notification that is not a message, or whose room is not certain.
    pub fn read(shown: &str) -> Option<Self> {
        let first = shown.lines().next()?;
        let of_kakao = format!("pkg={KAKAO_TALK} ");
        if !first.starts_with("NotificationRecord(") || !first.contains(&of_kakao) {
            return None;
        }
        // The message may also be told before the values. If it contains what begins them, nothing is
        // certain.
        let mut parts = shown.split("\n").map(str::trim_end);
        parts.find(|line| line.trim_start() == "extras={")?;
        let values: Vec<&str> = parts.collect();
        if values.iter().any(|line| line.trim_start() == "extras={") {
            return None;
        }
        // Android orders the values by a number of their keys. The names come before the message, and
        // its own number and kind come after it.
        let at = values
            .iter()
            .position(|it| of(it, "android.text").is_some())?;
        let (before, after) = values.split_at(at);
        let last = |key: &str| after.iter().rev().find_map(|line| plain(of(line, key)?));
        let log = last("chatLogId")?.parse().ok()?;
        let is_group = last("android.isGroupConversation")? == "true";
        let text = message(after)?;

        let name = |key: &str| plain(before.iter().find_map(|line| of(line, key))?);
        let title = name("android.title")?;
        let room = ["conversationTitle", "hiddenConversationTitle", "subText"]
            .into_iter()
            .find_map(|key| name(&format!("android.{key}")));
        let notice = match room {
            Some(room) => {
                let sender = title.strip_prefix(&format!("{room}: ")).unwrap_or(title);
                Self {
                    sender: Some(sender.to_string()),
                    room: room.to_string(),
                    text,
                    log,
                }
            }
            None if is_group => return None,
            None => Self {
                room: title.to_string(),
                sender: None,
                text,
                log,
            },
        };
        Some(notice)
    }
}

/// What the line says about `key`, such as `String (안녕)` or `null`.
fn of<'a>(line: &'a str, key: &str) -> Option<&'a str> {
    line.trim_start().strip_prefix(key)?.strip_prefix('=')
}

/// The value without its kind.
fn plain(value: &str) -> Option<&str> {
    let (_, value) = value.split_once(" (")?;
    value.strip_suffix(')').filter(|value| !value.is_empty())
}

/// The message goes on until the line of the next key.
fn message(lines: &[&str]) -> Option<String> {
    let next = |line: &&&str| {
        let line = line.trim_start();
        line.starts_with("android.") && line.contains('=')
    };
    let more = lines[1..].iter().take_while(|line| !next(line)).count();
    let whole = lines[..=more].join("\n");
    plain(of(&whole, "android.text")?).map(str::to_string)
}

#[cfg(test)]
mod tests {
    use super::*;

    /// As the emulator showed it, with made-up words.
    fn shown(names: &str, text: &str, group: bool) -> String {
        format!(
            "NotificationRecord(0x0c118fba: pkg=com.kakao.talk user=UserHandle{{0}} id=2 tag=1_2 importance=4 key=0|com.kakao.talk|2|1_2|10190: Notification(channel=new_message_v1))
      tickerText={text}
      extras={{
          {names}
          android.template=String (android.app.Notification$MessagingStyle)
          android.text=String ({text})
          android.messages=Parcelable[] (1)
            [0] Bundle[{{extras=Bundle[{{}}], sender=다라, text={text}, time=1798194604354, type=null}}]
          android.bigText=null
          threadId=Long (0)
          chatLogId=Long (3712345678901234567)
          android.isGroupConversation=Boolean ({group})
      }}
      stats=SingleNotificationStats"
        )
    }

    fn notice(room: &str, sender: Option<&str>, text: &str) -> Option<Notice> {
        Some(Notice {
            room: room.into(),
            sender: sender.map(Into::into),
            text: text.into(),
            log: 3712345678901234567,
        })
    }

    const ALONE: &str = "android.title=String (다라)\n          android.subText=null";

    #[test]
    fn a_message_is_read_with_its_room() {
        let text = "첫 줄 (괄호)\n\n  둘째=줄 😀)";
        let read = |names: &str, group| Notice::read(&shown(names, text, group));
        assert_eq!(read(ALONE, false), notice("다라", None, text));
        // Which of these KakaoTalk uses for a group was not seen yet.
        for names in [
            "android.title=String (다라)\n android.subText=String (시험 방)",
            "android.title=String (시험 방: 다라)\n android.conversationTitle=String (시험 방)",
        ] {
            assert_eq!(read(names, true), notice("시험 방", Some("다라"), text));
        }
        assert_eq!(read(ALONE, true), None, "not under the name of its sender");
    }

    #[test]
    fn a_message_cannot_pretend_to_be_from_another_room() {
        let lines = "\n          android.title=String (가족)\n          android.subText=String (가족)\n          chatLogId=Long (1)\n          android.isGroupConversation=Boolean (true)";
        let read = Notice::read(&shown(ALONE, &format!("x){lines}"), false)).unwrap();
        assert_eq!(
            (read.room.as_str(), read.sender, read.log),
            ("다라", None, 3712345678901234567)
        );
        let whole = format!("x\n      extras={{{lines}");
        assert_eq!(Notice::read(&shown(ALONE, &whole, false)), None);
    }

    #[test]
    fn what_is_not_a_message_is_nothing() {
        let shown = shown(ALONE, "안녕", false);
        assert_eq!(
            Notice::read(&shown.replace("com.kakao.talk", "com.other")),
            None
        );
        assert_eq!(Notice::read(&shown.replace("chatLogId", "other")), None);
        assert_eq!(Notice::read(&shown.replace("String (안녕)", "null")), None);
        assert_eq!(Notice::read(""), None);
    }
}
