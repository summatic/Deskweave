import { useState } from "react";
import { AgentIcon, PlusIcon } from "../icons.tsx";
import { below, ContextMenu, type Point } from "../popover.tsx";
import { ChannelBots } from "../slack/ChannelBots.tsx";
import type { Settings } from "../slack/model.ts";
import { MenuPart } from "../work/MenuPart.tsx";
import { newId } from "../workflows/model.ts";
import { modelOf } from "./model.ts";
import { useBots } from "./store.ts";

interface BotMenuProps {
  slack: Settings | null;
  onOpen(kind: string, params?: object): void;
}

/** The user's own bots and those that work in a channel. */
export function BotMenu({ slack, onOpen }: BotMenuProps) {
  const { bots, problems } = useBots();
  const [adding, setAdding] = useState<Point>();
  const choose = (kind: string, params: object) => () => {
    setAdding(undefined);
    onOpen(kind, params);
  };
  const actions = (
    <>
      <button className="quiet" title="일하는 에이전트와 봇을 한곳에서 관리하기" onClick={() => onOpen("manage")}>
        관리
      </button>
      <button
        className="quiet"
        aria-label="봇 추가"
        title="봇 추가"
        aria-expanded={adding !== undefined}
        onClick={({ currentTarget }) => setAdding(below(currentTarget))}
      >
        <PlusIcon />
      </button>
      {adding && (
        <ContextMenu at={adding} onClose={() => setAdding(undefined)}>
          <button onClick={choose("bot", { bot: newId() })}>새 봇 만들기</button>
          <button onClick={choose("slack", { manage: true })}>채널 봇 추가</button>
        </ContextMenu>
      )}
    </>
  );
  return (
    <MenuPart name="bots" title="봇" actions={actions}>
      {bots?.map((bot) => (
        <button key={bot.id} className="quiet row work-row" title={bot.description} onClick={() => onOpen("bot", { bot: bot.id })}>
          <AgentIcon />
          <span className="work-title">{bot.name}</span>
          <span className="work-meta">{bot.paused ? "쉬는 중" : modelOf(bot)}</span>
        </button>
      ))}
      <ChannelBots slack={slack} onOpen={onOpen} />
      {problems.map((problem) => (
        <p key={problem} className="note work-note error" role="alert">
          봇 파일을 읽지 못했습니다. {problem}
        </p>
      ))}
    </MenuPart>
  );
}
