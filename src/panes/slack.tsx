import { invoke } from "@tauri-apps/api/core";
import { type FormEvent, useCallback, useEffect, useState } from "react";
import { definePane, type PaneProps } from "../pane.ts";
import { AgentChooser } from "../slack/AgentChooser.tsx";
import { AgentComposer } from "../slack/AgentComposer.tsx";
import { type Feed, type Message, withNewest, withOlder } from "../slack/feed.ts";
import manifest from "../slack/manifest.json";
import { type Channel, lastWritten, type Settings } from "../slack/model.ts";
import { markRead } from "../slack/seen.ts";
import { type Piece, parseSlackText } from "../slack/text.ts";
import { usePolling } from "../polling.ts";
import "../slack/slack.css";

interface Params {
  channel: string;
  /** Whether the choice of channels and bots is open. */
  manage: boolean;
}

const REFRESH_MS = 10_000;
const NEW_APP_URL = `https://api.slack.com/apps?new_app=1&manifest_json=${encodeURIComponent(JSON.stringify(manifest))}`;

const openLink = (url: string) => invoke<void>("open_link", { url });

function SlackPane({ visible, params, setParams, setTitle, notify }: PaneProps<Params>) {
  const [settings, setSettings] = useState<Settings>();
  const choosing = params.manage ?? false;
  const setChoosing = (manage: boolean) => setParams({ manage });
  const channel = settings?.channels.find(({ id }) => id === params.channel) ?? settings?.channels[0];

  /** Runs a command that returns the changed settings. */
  const change = useCallback(
    async (command: string, args?: Record<string, unknown>) => {
      try {
        setSettings(await invoke<Settings>(command, args));
        notify("");
      } catch (error) {
        notify(String(error));
      }
    },
    [notify],
  );

  usePolling(
    visible,
    "",
    async (isCurrent) => {
      try {
        const settings = await invoke<Settings>("slack_settings");
        if (isCurrent()) setSettings(settings);
      } catch (error) {
        notify(String(error));
      }
    },
    REFRESH_MS / 2,
  );
  const agents = settings?.agents.filter((agent) => agent.channel === channel?.id) ?? [];
  useEffect(() => {
    if (!settings || !visible || !document.hasFocus()) return;
    for (const agent of agents) markRead(agent, lastWritten(settings, agent));
  }, [settings, visible, channel?.id]);
  useEffect(() => setTitle(channel ? `Slack #${channel.name}` : "Slack"), [setTitle, channel?.name]);

  const open = (url: string) => void openLink(url).catch((error) => notify(String(error)));

  if (!settings) return <div className="slack" />;
  if (settings.team === null) {
    return <Connect open={open} connect={(token) => change("slack_connect", { token })} />;
  }
  if (!settings.enabled) {
    return (
      <div className="slack slack-center">
        <p>Slack이 꺼져 있습니다. 꺼져 있는 동안에는 Slack에 접속하지 않습니다.</p>
        <button onClick={() => change("slack_enable", { enabled: true })}>켜기</button>
      </div>
    );
  }
  return (
    <div className="slack">
      <nav>
        {settings.channels.map(({ id, name }) => (
          <button key={id} aria-pressed={id === channel?.id} onClick={() => setParams({ channel: id })}>
            #{name}
          </button>
        ))}
        <button aria-expanded={choosing} onClick={() => setChoosing(!choosing)}>
          채널과 봇 관리
        </button>
      </nav>
      {(choosing || !channel) && (
        <section className="slack-manage">
          <ChannelChooser
            chosen={settings.channels}
            choose={(channels) => {
              // Stay open after the first channel, which would otherwise close the list.
              setChoosing(true);
              void change("slack_set_channels", { channels });
            }}
          />
          {channel && <AgentChooser key={channel.id} settings={settings} channel={channel} change={change} open={open} />}
          <footer>
            <span>{settings.team}</span>
            <button onClick={() => change("slack_enable", { enabled: false })}>Slack 끄기</button>
            <button onClick={() => change("slack_disconnect")}>연결 끊기</button>
          </footer>
        </section>
      )}
      {channel && <ChannelFeed key={channel.id} channel={channel.id} visible={visible} open={open} />}
      {channel && agents.length > 0 && (
        <AgentComposer key={`to:${channel.id}`} settings={settings} channel={channel} agents={agents} onConnect={() => setChoosing(true)} />
      )}
    </div>
  );
}

function Connect({ open, connect }: { open(url: string): void; connect(token: string): Promise<void> }) {
  const [token, setToken] = useState("");
  const [busy, setBusy] = useState(false);

  async function submit(event: FormEvent) {
    event.preventDefault();
    setBusy(true);
    await connect(token);
    setBusy(false);
  }

  return (
    <form className="slack slack-connect" onSubmit={submit}>
      <h2>Slack 연결</h2>
      <p>먼저 고른 채널을 읽기만 합니다. 보내기는 연결한 뒤에 따로 켭니다. 토큰은 이 창의 키체인 항목에만 저장됩니다.</p>
      <ol>
        <li>
          <button type="button" onClick={() => open(NEW_APP_URL)}>
            Slack 앱 만들기
          </button>
          를 눌러 워크스페이스를 고르고 Create를 누릅니다.
        </li>
        <li>Install App에서 워크스페이스에 설치합니다. 회사 워크스페이스는 관리자 승인이 필요할 수 있습니다.</li>
        <li>OAuth & Permissions의 Bot User OAuth Token을 붙여 넣습니다.</li>
      </ol>
      <div className="slack-token">
        <input
          type="password"
          aria-label="Bot User OAuth Token"
          placeholder="xoxb-…"
          autoComplete="off"
          value={token}
          onChange={(event) => setToken(event.target.value)}
        />
        <button disabled={busy || token.trim() === ""}>{busy ? "확인 중…" : "연결"}</button>
      </div>
    </form>
  );
}

function ChannelChooser({ chosen, choose }: { chosen: Channel[]; choose(channels: Channel[]): void }) {
  const [invited, setInvited] = useState<Channel[]>();
  const [error, setError] = useState("");

  const load = useCallback(async () => {
    try {
      setInvited(await invoke<Channel[]>("slack_invited_channels"));
      setError("");
    } catch (reason) {
      setError(String(reason));
    }
  }, []);
  useEffect(() => void load(), [load]);

  const isChosen = (id: string) => chosen.some((channel) => channel.id === id);
  // Channels the app was removed from stay listed so that they can be unchecked.
  const gone = chosen.filter(({ id }) => !invited?.some((channel) => channel.id === id));
  return (
    <>
      <p>
        볼 채널에서 <code>/invite @Deskweave</code>를 입력한 뒤 여기서 고릅니다.{" "}
        <button onClick={load}>목록 새로 고침</button>
      </p>
      {error && <p className="slack-error">{error}</p>}
      {invited?.length === 0 && <p>아직 앱을 초대한 채널이 없습니다.</p>}
      {[...(invited ?? []), ...gone].map((channel) => (
        <label key={channel.id}>
          <input
            type="checkbox"
            checked={isChosen(channel.id)}
            onChange={() =>
              choose(
                isChosen(channel.id)
                  ? chosen.filter(({ id }) => id !== channel.id)
                  : [...chosen, channel],
              )
            }
          />
          #{channel.name}
        </label>
      ))}
    </>
  );
}

interface FeedProps {
  channel: string;
  visible: boolean;
  open(url: string): void;
}

function ChannelFeed({ channel, visible, open }: FeedProps) {
  const [feed, setFeed] = useState<Feed>();
  const [error, setError] = useState("");
  const [loadingOlder, setLoadingOlder] = useState(false);

  useEffect(() => {
    if (!visible) return;
    let timer: number | undefined;
    let stopped = false;
    async function refresh() {
      try {
        const page = await invoke<Feed>("slack_messages", { channel });
        if (stopped) return;
        setFeed((feed) => (feed ? withNewest(feed, page) : page));
        setError("");
      } catch (reason) {
        if (stopped) return;
        setError(String(reason));
      }
      timer = window.setTimeout(refresh, REFRESH_MS);
    }
    void refresh();
    return () => {
      stopped = true;
      window.clearTimeout(timer);
    };
  }, [channel, visible]);

  async function loadOlder(before: string) {
    setLoadingOlder(true);
    try {
      const page = await invoke<Feed>("slack_messages", { channel, before });
      // A refresh in the meantime may have replaced the messages this page belongs before.
      setFeed((feed) => (feed?.messages[0]?.ts === before ? withOlder(feed, page) : feed));
    } catch (reason) {
      setError(String(reason));
    }
    setLoadingOlder(false);
  }

  return (
    <>
      {error && <p className="slack-error">{error}</p>}
      <div className="slack-scroll">
        <div>
          {feed?.hasMore && (
            <button disabled={loadingOlder} onClick={() => loadOlder(feed.messages[0].ts)}>
              이전 메시지 보기
            </button>
          )}
          {feed?.messages.length === 0 && <p>메시지가 없습니다.</p>}
          {!feed && !error && <p>불러오는 중…</p>}
          {feed?.messages.map((message) => (
            <MessageView key={message.ts} message={message} open={open}>
              {message.replies > 0 && <Replies channel={channel} message={message} open={open} />}
            </MessageView>
          ))}
        </div>
      </div>
    </>
  );
}

interface MessageProps {
  message: Message;
  open(url: string): void;
  children?: React.ReactNode;
}

function MessageView({ message, open, children }: MessageProps) {
  return (
    <article>
      <header>
        <strong>{message.author}</strong>
        {message.via && <span className="slack-via">{message.via} 앱으로 보냄</span>}
        <button className="slack-link" title="Slack에서 열기" onClick={() => open(message.link)}>
          {formatTime(message.ts)}
        </button>
      </header>
      <div className="slack-text">
        <Pieces pieces={parseSlackText(message.text)} open={open} />
        {message.text === "" && message.files.length === 0 && "여기서 표시할 수 없는 메시지입니다. 시각을 누르면 Slack에서 열립니다."}
      </div>
      {message.files.map((name, index) => (
        <button key={index} className="slack-link" onClick={() => open(message.link)}>
          파일: {name}
        </button>
      ))}
      {children}
    </article>
  );
}

function Replies({ channel, message, open }: { channel: string; message: Message; open(url: string): void }) {
  const [shown, setShown] = useState(false);
  const [replies, setReplies] = useState<Message[]>([]);
  const [error, setError] = useState("");

  useEffect(() => {
    if (!shown) return;
    let stopped = false;
    invoke<Message[]>("slack_replies", { channel, thread: message.ts }).then(
      (replies) => {
        if (stopped) return;
        setReplies(replies);
        setError("");
      },
      (reason) => stopped || setError(String(reason)),
    );
    return () => {
      stopped = true;
    };
  }, [shown, channel, message.ts, message.replies]);

  return (
    <div className="slack-replies">
      <button className="slack-link" aria-expanded={shown} onClick={() => setShown(!shown)}>
        답글 {message.replies}개 {shown ? "접기" : "보기"}
      </button>
      {shown && error && <p className="slack-error">{error}</p>}
      {shown && replies.map((reply) => <MessageView key={reply.ts} message={reply} open={open} />)}
    </div>
  );
}

function Pieces({ pieces, open }: { pieces: Piece[]; open(url: string): void }) {
  return pieces.map((piece, index) => {
    switch (piece.kind) {
      case "text":
        return piece.text;
      case "code":
        return <code key={index}>{piece.text}</code>;
      case "mention":
        return <b key={index}>{piece.text}</b>;
      case "link":
        return (
          <button key={index} className="slack-link" title={piece.url} onClick={() => open(piece.url)}>
            {piece.text}
          </button>
        );
      default: {
        const Tag = ({ bold: "strong", italic: "em", strike: "s" } as const)[piece.kind];
        return (
          <Tag key={index}>
            <Pieces pieces={piece.children} open={open} />
          </Tag>
        );
      }
    }
  });
}

function formatTime(ts: string): string {
  return new Date(Number(ts) * 1000).toLocaleString("ko-KR", {
    month: "short",
    day: "numeric",
    hour: "numeric",
    minute: "2-digit",
  });
}

export default definePane<Params>({ title: "Slack", component: SlackPane });
