import { invoke } from "@tauri-apps/api/core";
import { Fragment, useCallback, useEffect, useState } from "react";
import { Avatar } from "../avatar.tsx";
import { clockOf, dayOf, follows } from "../days.ts";
import { ChevronIcon, DocumentIcon } from "../icons.tsx";
import { definePane, type PaneProps } from "../pane.ts";
import { AgentChooser } from "../slack/AgentChooser.tsx";
import { AgentComposer } from "../slack/AgentComposer.tsx";
import { Connect } from "../slack/Connect.tsx";
import { type Feed, type Message, withNewest, withOlder } from "../slack/feed.ts";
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

  /** Answers why nothing was connected, or nothing. */
  async function connect(reader: string, sender: string) {
    let connected: Settings | undefined;
    try {
      connected = await invoke<Settings>("slack_connect", { token: reader });
      if (sender) connected = await invoke<Settings>("slack_connect_sender", { token: sender });
      notify("");
    } catch (error) {
      if (!connected) return String(error);
      notify(`읽기만 연결했습니다. 채널을 고른 뒤 보내기 연결에서 다시 해 주세요. ${String(error)}`);
    }
    setSettings(connected);
    return "";
  }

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
    return <Connect open={open} connect={connect} />;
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
    <div className="slack-window">
      {settings.channels.length > 1 && (
        <nav>
          {settings.channels.map(({ id, name }) => (
            <button key={id} className="quiet row" aria-current={id === channel?.id} onClick={() => setParams({ channel: id })}>
              <span className="muted">#</span> {name}
            </button>
          ))}
        </nav>
      )}
      <div className="slack">
        <header className="bar">
          <h2 className="bar-title">
            {channel && <span className="muted">#</span>} {channel?.name ?? settings.team}
          </h2>
          {channel && (
            <button className="quiet" onClick={() => setChoosing(!choosing)}>
              {choosing ? "대화로 돌아가기" : "채널과 봇 관리"}
            </button>
          )}
        </header>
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
              <button className="quiet muted" onClick={() => change("slack_disconnect")}>연결 끊기</button>
            </footer>
          </section>
        )}
        {channel && !choosing && <ChannelFeed key={channel.id} channel={channel.id} visible={visible} open={open} />}
        {channel && agents.length > 0 && (
          // Only hidden, so that what was typed is still there afterwards.
          <div key={`to:${channel.id}`} hidden={choosing}>
            <AgentComposer settings={settings} channel={channel} agents={agents} onConnect={() => setChoosing(true)} />
          </div>
        )}
      </div>
    </div>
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
      {error && <p className="error">{error}</p>}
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
      {error && <p className="error">{error}</p>}
      <div className="slack-scroll">
        <div>
          {feed?.hasMore && (
            <button disabled={loadingOlder} onClick={() => loadOlder(feed.messages[0].ts)}>
              이전 메시지 보기
            </button>
          )}
          {feed?.messages.length === 0 && <p>메시지가 없습니다.</p>}
          {!feed && !error && <p>불러오는 중…</p>}
          {feed && (
            <Messages messages={feed.messages} open={open}>
              {(message) => message.replies > 0 && <Replies channel={channel} message={message} open={open} />}
            </Messages>
          )}
        </div>
      </div>
    </>
  );
}

interface MessagesProps {
  messages: Message[];
  open(url: string): void;
  /** The message that these answer. */
  to?: Message;
  /** What stands below a message. */
  children?(message: Message): React.ReactNode;
}

/** As in Slack: a picture and a name, and what the same person writes next without them. */
function Messages({ messages, open, to, children }: MessagesProps) {
  const said = messages.map(({ author, via, ts }) => ({ by: `${author}\n${via ?? ""}`, at: Number(ts) * 1000 }));
  return messages.map((message, index) => {
    const { at } = said[index];
    const { newDay, goesOn } = follows(said[index - 1] ?? (to && { by: "", at: Number(to.ts) * 1000 }), said[index]);
    const time = (
      <button className="slack-time" title="Slack에서 열기" onClick={() => open(message.link)}>
        {clockOf(at)}
      </button>
    );
    return (
      <Fragment key={message.ts}>
        {newDay && <div className="day">{dayOf(at)}</div>}
        <article className="slack-message">
          {goesOn ? time : <Avatar name={message.author} photo={message.photo} />}
          <div>
            {!goesOn && (
              <header>
                <strong>{message.author}</strong>
                {message.via && <span className="tag">{message.via} 앱</span>}
                {time}
              </header>
            )}
            <div className="slack-text">
              <Pieces pieces={parseSlackText(message.text)} open={open} />
              {message.text === "" && message.files.length === 0 && "여기서 표시할 수 없는 메시지입니다. 시각을 누르면 Slack에서 열립니다."}
            </div>
            {message.files.map((name, index) => (
              <button key={index} className="slack-file" title="Slack에서 열기" onClick={() => open(message.link)}>
                <DocumentIcon /> {name}
              </button>
            ))}
            {children?.(message)}
          </div>
        </article>
      </Fragment>
    );
  });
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
      <button className="quiet slack-thread" aria-expanded={shown} onClick={() => setShown(!shown)}>
        답글 {message.replies}개 <ChevronIcon />
      </button>
      {shown && error && <p className="error">{error}</p>}
      {shown && <Messages messages={replies} open={open} to={message} />}
    </div>
  );
}

function Pieces({ pieces, open }: { pieces: Piece[]; open(url: string): void }) {
  return pieces.map((piece, index) => {
    switch (piece.kind) {
      case "text":
        return piece.text;
      case "code":
        return piece.text.includes("\n") ? (
          <pre key={index} className="code">
            {piece.text}
          </pre>
        ) : (
          <code key={index}>{piece.text}</code>
        );
      case "mention":
        return (
          <span key={index} className="slack-mention">
            {piece.text}
          </span>
        );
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

export default definePane<Params>({ title: "Slack", component: SlackPane });
