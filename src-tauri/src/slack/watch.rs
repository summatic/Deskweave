//! Keeps looking at the channels of the added agents, also while no page shows them, and tells
//! whether they can be reached. Slack does not tell whether an agent itself is running, so that is
//! never claimed: there is only the time of its last message.

use std::collections::HashMap;
use std::sync::{Mutex, MutexGuard};

use serde::Serialize;

use super::{Client, Settings};

#[derive(Clone, Copy, Debug, Default, PartialEq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum Connection {
    /// No token.
    #[default]
    None,
    Off,
    /// Not looked yet.
    Checking,
    Connected,
    /// Tried again by itself.
    Lost,
}

#[derive(Clone, Debug, Default, PartialEq, Serialize)]
pub struct Status {
    pub connection: Connection,
    pub problem: Option<String>,
    /// By channel ID, for those with an agent.
    pub channels: HashMap<String, ChannelStatus>,
}

#[derive(Clone, Debug, Default, PartialEq, Serialize)]
pub struct ChannelStatus {
    pub problem: Option<String>,
    /// Slack's `ts` of each agent's last message, by the agent's ID.
    pub last: HashMap<String, String>,
}

#[derive(Default)]
pub struct Watch(Mutex<Status>);

impl Watch {
    pub fn status(&self) -> Status {
        self.lock().clone()
    }

    /// Forgets what it knew, because the connection changed.
    pub fn reset(&self, settings: &Settings) {
        let connection = match settings {
            Settings { team: None, .. } => Connection::None,
            Settings { enabled: false, .. } => Connection::Off,
            _ => Connection::Checking,
        };
        *self.lock() = Status {
            connection,
            ..Status::default()
        };
    }

    /// Why a message to this channel would not arrive.
    pub fn problem(&self, channel: &str) -> Option<String> {
        let status = self.lock();
        match status.connection {
            Connection::Connected => match status.channels.get(channel) {
                Some(channel) => channel.problem.clone(),
                None => Some("채널을 확인하고 있습니다. 잠시 뒤 다시 보내 주세요.".into()),
            },
            Connection::Checking => {
                Some("연결을 확인하고 있습니다. 잠시 뒤 다시 보내 주세요.".into())
            }
            _ => Some(status.problem.clone().unwrap_or_default()),
        }
    }

    /// Returns whether Slack answered.
    pub fn look(&self, settings: &Settings, client: Result<&mut Client, String>) -> bool {
        let looked = client.and_then(|client| {
            client.check()?;
            let mut channels: HashMap<String, ChannelStatus> = HashMap::new();
            for agent in &settings.agents {
                if channels.contains_key(&agent.channel) {
                    continue;
                }
                let status = match client.last_written(&agent.channel) {
                    Ok(last) => ChannelStatus {
                        problem: None,
                        last,
                    },
                    Err(problem) => ChannelStatus {
                        problem: Some(problem),
                        // What was known before is still true.
                        last: self
                            .lock()
                            .channels
                            .get(&agent.channel)
                            .map(|known| known.last.clone())
                            .unwrap_or_default(),
                    },
                };
                channels.insert(agent.channel.clone(), status);
            }
            Ok(channels)
        });
        let mut status = self.lock();
        match looked {
            Ok(channels) => {
                *status = Status {
                    connection: Connection::Connected,
                    problem: None,
                    channels,
                };
                true
            }
            Err(problem) => {
                status.connection = Connection::Lost;
                status.problem = Some(problem);
                false
            }
        }
    }

    fn lock(&self) -> MutexGuard<'_, Status> {
        self.0.lock().unwrap_or_else(|err| err.into_inner())
    }
}
