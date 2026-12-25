//! Finds what the agents answered to the secretary's messages, in the threads below them.

use std::collections::HashMap;
use std::time::{Duration, Instant};

use super::{Client, Settings};
use crate::core::talk::{origin, ChannelAnswer};
use crate::records::{Send, SendState};

/// How long an answer is waited for.
const WAITED_MS: u64 = 24 * 60 * 60 * 1000;
/// Each one waited for costs a call to Slack.
const MOST_WAITED: usize = 10;
/// Agents write in several messages, or fill in one that says that they work on it. So an answer
/// counts once it has stayed the same for this long.
const SETTLED: Duration = Duration::from_secs(60);
/// The secretary reads this many for each message, so that a talkative agent does not use up the
/// plan. More are only in Slack.
const MOST_ANSWERS: usize = 5;

#[derive(Debug, PartialEq)]
pub struct Found {
    /// The message that it answers.
    pub send: String,
    pub ts: String,
    pub text: String,
}

/// What was last seen below each message, and since when.
#[derive(Default)]
pub struct Answers(HashMap<String, (Found, Instant)>);

impl Answers {
    /// `at` is `now` in Unix milliseconds. A thread that cannot be read is looked at again next time.
    pub fn look(
        &mut self,
        client: &mut Client,
        settings: &Settings,
        sends: &[Send],
        known: &[ChannelAnswer],
        at: u64,
        now: Instant,
    ) -> Vec<Found> {
        let of = |send: &Send| known.iter().filter(|answer| answer.send == send.id).count();
        let waited = sends.iter().rev().filter(|send| {
            send.state == SendState::Sent
                && at.saturating_sub(send.at) < WAITED_MS
                && settings.agent(&send.channel, &send.agent).is_some()
                && origin(sends, send).is_some()
                && of(send) < MOST_ANSWERS
        });
        let mut settled = Vec::new();
        let mut seen = HashMap::new();
        for send in waited.take(MOST_WAITED) {
            let Some(thread) = send.link.as_deref().and_then(ts_of) else {
                continue;
            };
            let before = self.0.remove(&send.id);
            let Ok(replies) = client.replies(&send.channel, &thread) else {
                seen.extend(before.map(|before| (send.id.clone(), before)));
                continue;
            };
            let read = known.iter().filter(|answer| answer.send == send.id);
            let read = read.map(|answer| answer.ts.as_str()).max().unwrap_or("");
            // The same number of digits, so the order of the texts is that of the times.
            let new = replies
                .iter()
                .filter(|reply| reply.from == send.agent && reply.ts.as_str() > read);
            let new: Vec<_> = new.collect();
            let Some(last) = new.last() else { continue };
            let texts: Vec<&str> = new.iter().map(|reply| reply.text.as_str()).collect();
            let found = Found {
                send: send.id.clone(),
                ts: last.ts.clone(),
                text: texts.join("\n\n"),
            };
            let since = match before {
                Some((before, since)) if before == found => since,
                _ => now,
            };
            if now.duration_since(since) >= SETTLED && !found.text.trim().is_empty() {
                settled.push(found);
            } else {
                seen.insert(send.id.clone(), (found, since));
            }
        }
        self.0 = seen;
        settled
    }
}

/// Slack's time of a message, from the link to it.
fn ts_of(link: &str) -> Option<String> {
    let digits = link.rsplit_once("/p")?.1;
    let (seconds, rest) = digits.split_at_checked(digits.len().checked_sub(6)?)?;
    let is_number = digits.bytes().all(|byte| byte.is_ascii_digit());
    (is_number && !seconds.is_empty()).then(|| format!("{seconds}.{rest}"))
}

#[cfg(test)]
mod tests {
    use super::ts_of;

    #[test]
    fn a_link_tells_the_time_of_its_message() {
        let link = "https://example.slack.com/archives/C1/p1700000000000100";
        assert_eq!(ts_of(link).unwrap(), "1700000000.000100");
        for link in [
            "",
            "https://example.slack.com/archives/C1/p12",
            "a/pb000000",
        ] {
            assert_eq!(ts_of(link), None, "{link}");
        }
    }
}
