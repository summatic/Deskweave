import { AgentIcon, PlusIcon } from "../icons.tsx";
import { KakaoRow } from "../kakao/KakaoRow.tsx";
import { Popover } from "../popover.tsx";
import type { Secretary } from "../secretary/model.ts";
import { ChannelBots } from "../slack/ChannelBots.tsx";
import type { Settings } from "../slack/model.ts";
import { newId } from "../workflows/model.ts";
import { modelOf } from "./model.ts";
import { useBots } from "./store.ts";

interface BotMenuProps {
  secretary: Secretary;
  slack: Settings | null;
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
        <button className="quiet" title="일하는 에이전트와 봇을 한곳에서 관리하기" onClick={() => onOpen("manage")}>
          관리
        </button>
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
        <button className="quiet row work-row" onClick={onSecretary}>
          <AgentIcon />
          <span className="work-title">비서</span>
          <span className="work-meta">{secretary.ready ? (secretary.model ?? "준비됨") : "연결 안 됨"}</span>
        </button>
        {bots?.map((bot) => (
          <button key={bot.id} className="quiet row work-row" title={bot.description} onClick={() => onOpen("bot", { bot: bot.id })}>
            <AgentIcon />
            <span className="work-title">{bot.name}</span>
            <span className="work-meta">{bot.paused ? "쉬는 중" : modelOf(bot)}</span>
          </button>
        ))}
        <ChannelBots slack={slack} onOpen={onOpen} />
        <KakaoRow onOpen={onOpen} />
        {problems.map((problem) => (
          <p key={problem} className="note work-note error" role="alert">
            봇 파일을 읽지 못했습니다. {problem}
          </p>
        ))}
      </div>
    </>
  );
}
