import { createContext, useContext, useEffect, useRef } from "react";
import type { Item } from "../inbox/items.ts";
import { definePane, type PaneProps } from "../pane.ts";
import { Chat } from "../secretary/Chat.tsx";
import { useChat } from "../secretary/store.ts";
import { CHAT_OUTPUT, markOutput, markRead } from "../terminal-output.ts";

/** What the conversation shows of the rest of the window. */
export const AroundChat = createContext<{ waiting: number; failed: Item[] }>({ waiting: 0, failed: [] });

function ChatPane({ visible, open, notify }: PaneProps) {
  const around = useContext(AroundChat);
  const { turns } = useChat();
  const reply = turns.filter(({ from }) => from === "secretary").at(-1);
  const since = useRef(Date.now());
  useEffect(() => {
    if (visible) markRead(CHAT_OUTPUT);
    else if (reply && reply.at > since.current) markOutput(CHAT_OUTPUT);
    if (reply) since.current = Math.max(since.current, reply.at);
  }, [visible, reply?.id]);
  return <Chat {...around} onOpen={open} onFeedback={() => open("feedback")} notify={notify} />;
}

export default definePane({ title: "비서", stays: true, listed: false, component: ChatPane });
