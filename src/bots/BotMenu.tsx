import { AgentIcon, ChannelIcon, PlusIcon } from "../icons.tsx";
import { AGENT_NAMES } from "../panes/agents-model.ts";
import { Popover } from "../popover.tsx";
import type { Secretary } from "../secretary/model.ts";
import type { SlackState } from "../work/use-work.ts";
import { newId } from "../workflows/model.ts";
import { useBots } from "./store.ts";

interface BotMenuProps {
  secretary: Secretary;
  slack: SlackState | null;
  onOpen(kind: string, params?: object): void;
  /** Goes to the chat. */
  onSecretary(): void;
}

/** The secretary, which is always there, the user's own bots and those that work in a channel. */
export function BotMenu({ secretary, slack, onOpen, onSecretary }: BotMenuProps) {
  const { bots, problems } = useBots();
  return (
    <>
      <div className="work-head bot-head">
        <h2>봇</h2>
        <Popover label={<PlusIcon />} title="봇 추가">
          {(close) => {
            const choose = (kind: string, params: object) => () => {
              close();
              onOpen(kind, params);
            };
            return (
              <>
                <button onClick={choose("bot", { bot: newId() })}>새 봇 만들기</button>
                <button onClick={choose("slack", { manage: true })}>채널 봇 추가</button>
              </>
            );
          }}
        </Popover>
      </div>
      <div className="bot-list">
        <button className="work-row" onClick={onSecretary}>
          <AgentIcon />
          <span className="work-title">비서</span>
          <span className="work-meta">{secretary.ready ? (secretary.model ?? "준비됨") : "연결 안 됨"}</span>
        </button>
        {bots?.map((bot) => (
          <button key={bot.id} className="work-row" title={bot.description} onClick={() => onOpen("bot", { bot: bot.id })}>
            <AgentIcon />
            <span className="work-title">{bot.name}</span>
            <span className="work-meta">{bot.choice ? bot.choice.model || AGENT_NAMES[bot.choice.agent] : "난이도별"}</span>
          </button>
        ))}
        <button className="work-row" onClick={() => onOpen("slack")}>
          <ChannelIcon />
          <span className="work-title">Slack</span>
          <span className="work-meta">{describeSlack(slack)}</span>
        </button>
        {problems.map((problem) => (
          <p key={problem} className="work-note" role="alert">
            봇 파일을 읽지 못했습니다. {problem}
          </p>
        ))}
      </div>
    </>
  );
}

function describeSlack(slack: SlackState | null): string {
  if (!slack?.team) return "연결 안 됨";
  return slack.enabled ? `채널 ${slack.channels.length}개` : "꺼짐";
}
