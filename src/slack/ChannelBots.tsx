import { ChannelIcon } from "../icons.tsx";
import { channelName, describeLast, lastWritten, reachOf, type Settings } from "./model.ts";
import { isUnread } from "./seen.ts";
import "./bots.css";

interface ChannelBotsProps {
  /** Null until it was read once. */
  slack: Settings | null;
  onOpen(kind: string, params?: object): void;
}

/** The agents that are reached through Slack. They stay in the list whether or not they can be reached. */
export function ChannelBots({ slack, onOpen }: ChannelBotsProps) {
  return (
    <>
      {slack?.agents.map((agent) => {
        const reach = reachOf(slack, agent.channel);
        const last = lastWritten(slack, agent);
        const unread = isUnread(agent, last);
        return (
          <button
            key={`${agent.channel}/${agent.id}`}
            className="quiet row work-row"
            title={reach.problem ?? "Slack 채널과의 연결 상태입니다. 봇이 켜져 있는지는 Slack이 알려 주지 않습니다."}
            onClick={() => onOpen("slack", { channel: agent.channel, manage: false })}
          >
            <ChannelIcon />
            <span className="work-title">
              {agent.name} {unread && <span className="bot-unread">새 글</span>}
              <small>
                #{channelName(slack, agent.channel)} · {describeLast(last, Date.now())}
              </small>
            </span>
            <span className="bot-reach" data-reach={reach.state}>
              {reach.label}
            </span>
          </button>
        );
      })}
      <button className="quiet row work-row" onClick={() => onOpen("slack", slack?.agents.length ? undefined : { manage: true })}>
        <ChannelIcon />
        <span className="work-title">Slack</span>
        <span className="work-meta">{describe(slack)}</span>
      </button>
    </>
  );
}

function describe(slack: Settings | null): string {
  if (!slack?.team) return "연결 안 됨";
  return slack.enabled ? `채널 ${slack.channels.length}개` : "꺼짐";
}
