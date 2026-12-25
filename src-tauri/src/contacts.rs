//! Whom the secretary may write to, from what the user set in the Slack and KakaoTalk panes.

use std::path::Path;

use crate::core::secretary::{Contact, Contacts};
use crate::{kakao, slack};

/// Settings that cannot be read allow nobody.
pub fn load(folder: &Path) -> Contacts {
    contacts(
        &slack::Settings::load(folder).unwrap_or_default(),
        &kakao::Settings::load(folder).unwrap_or_default(),
    )
}

pub fn contacts(slack: &slack::Settings, kakao: &kakao::Settings) -> Contacts {
    // Off means that the user does not want it used now.
    let agents = slack.agents.iter().filter(|_| slack.enabled);
    let agents = agents.map(|agent| {
        let channel = slack.channels.iter().find(|it| it.id == agent.channel);
        Contact {
            channel: agent.channel.clone(),
            channel_name: channel.map_or(&agent.channel, |it| &it.name).clone(),
            agent: agent.id.clone(),
            agent_name: agent.name.clone(),
            good_at: agent.good_at.trim().to_string(),
        }
    });
    let rooms = kakao.rooms.iter().filter(|_| kakao.enabled);
    let rooms = rooms.map(|room| Contact {
        channel: kakao::CHANNEL.into(),
        channel_name: kakao::NAME.into(),
        agent: room.clone(),
        agent_name: room.clone(),
        good_at: String::new(),
    });
    Contacts {
        all: agents.chain(rooms).collect(),
        kakao: kakao.enabled,
    }
}
