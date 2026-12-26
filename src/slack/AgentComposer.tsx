import { invoke } from "@tauri-apps/api/core";
import { type FormEvent, useRef, useState } from "react";
import { SendIcon } from "../icons.tsx";
import { sendToAgent, useChat } from "../secretary/store.ts";
import { StateMark } from "../state.tsx";
import { type Channel, type ChannelAgent, reachOf, SEND_NAMES, SEND_STATES, type Send, type Settings } from "./model.ts";

interface AgentComposerProps {
  settings: Settings;
  channel: Channel;
  agents: ChannelAgent[];
  /** Shows where sending is connected. */
  onConnect(): void;
}

/** Writes to a bot in the channel. Pressing send is the approval. */
export function AgentComposer({ settings, channel, agents, onConnect }: AgentComposerProps) {
  const [chosen, setChosen] = useState("");
  const [text, setText] = useState("");
  const [sending, setSending] = useState(false);
  const [error, setError] = useState("");
  /** Kept until the core has the text, so that a second try cannot send it twice. */
  const request = useRef("");
  const { sends } = useChat();
  const agent = agents.find(({ id }) => id === chosen) ?? agents[0];
  const reach = reachOf(settings, channel.id);

  const submit = async (event: FormEvent) => {
    event.preventDefault();
    request.current ||= crypto.randomUUID();
    setSending(true);
    setError("");
    try {
      const sent = await sendToAgent(request.current, channel.id, agent.id, text);
      request.current = "";
      setText("");
      if (sent.state !== "sent") setError(`${SEND_NAMES[sent.state]}: ${sent.reason ?? ""} 피드백 목록에서 다시 보낼 수 있습니다.`);
    } catch (cause) {
      setError(String(cause));
    } finally {
      setSending(false);
    }
  };
  return (
    <footer className="slack-send">
      <SendLog sends={sends.filter((send) => send.channel === channel.id)} />
      {settings.sender ? (
        <form onSubmit={submit}>
          <textarea
            aria-label={`${agent.name}에게 보낼 글`}
            placeholder={`${agent.name}에게 시킬 일이나 할 말`}
            rows={2}
            value={text}
            disabled={sending}
            onChange={(event) => {
              request.current = "";
              setText(event.target.value);
            }}
          />
          <div>
            <select
              aria-label="받는 봇"
              value={agent.id}
              disabled={sending}
              onChange={(event) => {
                request.current = "";
                setChosen(event.target.value);
              }}
            >
              {agents.map(({ id, name }) => (
                <option key={id} value={id}>
                  {name}에게
                </option>
              ))}
            </select>
            <button
              aria-label="보내기"
              title={sending ? "보내는 중…" : "보내기"}
              disabled={sending || text.trim() === "" || reach.state !== "connected"}
            >
              <SendIcon />
            </button>
          </div>
        </form>
      ) : (
        <p>
          지금은 읽기만 합니다. <button onClick={onConnect}>보내기 연결</button>
        </p>
      )}
      {settings.sender && reach.state !== "connected" && (
        <p className="error" role="alert">
          채널 연결: {reach.label}. 지금은 보낼 수 없습니다. {reach.problem}
        </p>
      )}
      {error && (
        <p className="error" role="alert">
          {error}
        </p>
      )}
    </footer>
  );
}

const time = new Intl.DateTimeFormat("ko-KR", { month: "short", day: "numeric", hour: "2-digit", minute: "2-digit", hour12: false });

/** What Deskweave sent or was going to send to this channel. Nothing is ever removed from it. */
function SendLog({ sends }: { sends: Send[] }) {
  if (sends.length === 0) return null;
  return (
    <details>
      <summary>보낸 기록 {sends.length}</summary>
      <ul>
        {[...sends].reverse().map((send) => (
          <li key={send.id}>
            <StateMark state={SEND_STATES[send.state]} />
            <span title={send.text}>
              {send.agent_name}: {send.text}
              <small>
                {time.format(send.at)} · {send.author === "secretary" ? "비서가 씀" : "내가 씀"} · {SEND_NAMES[send.state]}
                {send.automatic && " (자동)"}
                {send.reason && ` · ${send.reason}`}
              </small>
            </span>
            {send.link && <button onClick={() => void invoke("open_link", { url: send.link })}>열기</button>}
          </li>
        ))}
      </ul>
    </details>
  );
}
