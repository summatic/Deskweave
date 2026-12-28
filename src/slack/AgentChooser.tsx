import { invoke } from "@tauri-apps/api/core";
import { type FormEvent, useCallback, useEffect, useState } from "react";
import { CopyManifest } from "./CopyManifest.tsx";
import { APPS_URL } from "./manifest.ts";
import type { Channel, ChannelAgent, Poster, Settings } from "./model.ts";

interface AgentChooserProps {
  settings: Settings;
  channel: Channel;
  /** Runs a command that answers with the changed settings. */
  change(command: string, args?: Record<string, unknown>): Promise<void>;
  open(url: string): void;
}

/** Adds and removes the bots of a channel, and sets who gets messages without approval. */
export function AgentChooser({ settings, channel, change, open }: AgentChooserProps) {
  const [posters, setPosters] = useState<Poster[]>();
  const [error, setError] = useState("");

  const load = useCallback(async () => {
    try {
      setPosters(await invoke<Poster[]>("slack_posters", { channel: channel.id }));
      setError("");
    } catch (reason) {
      setError(String(reason));
    }
  }, [channel.id]);
  useEffect(() => void load(), [load]);

  const added = settings.agents.filter((agent) => agent.channel === channel.id);
  const others = posters?.filter(({ id }) => !added.some((agent) => agent.id === id)) ?? [];
  const set = (agent: ChannelAgent) => change("slack_set_agent", { agent });
  return (
    <>
      <h3>#{channel.name}의 봇</h3>
      <p>추가한 봇은 왼쪽 봇 목록에 늘 나옵니다.</p>
      {error && <p className="error">{error}</p>}
      <ul className="lines">
        {added.map((agent) => (
          <li key={agent.id}>
            <strong className="line-text">{agent.name}</strong>
            <button className="quiet muted" onClick={() => change("slack_remove_agent", { channel: channel.id, id: agent.id })}>빼기</button>
            <label className="slack-task">
              맡길 일
              <input
                title="적어 두면 비서가 이런 일에 이 봇을 제안합니다. 제안한 글은 늘 승인해야 나갑니다."
                placeholder="예: 식당 예약"
                maxLength={200}
                defaultValue={agent.good_at}
                onBlur={({ target }) => target.value.trim() !== agent.good_at && set({ ...agent, good_at: target.value.trim() })}
              />
            </label>
            <label title="비서가 쓴 글이 확인 없이 바로 나갑니다. 언제든 끌 수 있습니다.">
              <input
                type="checkbox"
                checked={agent.automatic}
                disabled={!settings.sender && !agent.automatic}
                onChange={() => set({ ...agent, automatic: !agent.automatic })}
              />
              비서의 글을 승인 없이 보내기
            </label>
          </li>
        ))}
        {others.map((poster) => (
          <li key={poster.id}>
            <span className="line-text">{poster.name}</span>
            <button onClick={() => set({ ...poster, channel: channel.id, automatic: false, good_at: "" })}>추가</button>
          </li>
        ))}
      </ul>
      {posters && added.length + others.length === 0 && <p>이 채널에서 찾은 봇이 없습니다. 봇이 글을 올리면 나옵니다.</p>}
      <SenderSettings sender={settings.sender} change={change} open={open} />
    </>
  );
}

function SenderSettings({ sender, change, open }: { sender: string | null } & Pick<AgentChooserProps, "change" | "open">) {
  const [token, setToken] = useState("");
  const [busy, setBusy] = useState(false);

  if (sender) {
    return (
      <p>
        보내기 연결됨: Slack에 <strong>{sender}</strong> 이름으로 올라갑니다.{" "}
        <button onClick={() => change("slack_disconnect_sender")}>보내기 끊기</button>
      </p>
    );
  }
  const submit = async (event: FormEvent) => {
    event.preventDefault();
    setBusy(true);
    await change("slack_connect_sender", { token });
    setBusy(false);
  };
  return (
    <details>
      <summary>보내기 연결 (꺼져 있음)</summary>
      <p>봇에게 보내는 글은 내 Slack 이름으로 올라가고, 옆에 Deskweave 앱으로 보냈다는 표시가 붙습니다.</p>
      <ol>
        <li>
          <button type="button" onClick={() => open(APPS_URL)}>
            Slack 앱 목록
          </button>
          에서 읽기에 쓴 앱을 고릅니다.
        </li>
        <li>
          처음에 보내기까지 준비했다면 이 단계는 건너뜁니다. 아니면 <strong>App Manifest</strong>의 내용을 아래 것으로 바꿔
          저장하고, <strong>Install App</strong>에서 다시 설치합니다. 늘어나는 권한은 <code>chat:write</code> 하나입니다.
          <CopyManifest sending />
        </li>
        <li>OAuth & Permissions의 User OAuth Token을 붙여 넣습니다.</li>
      </ol>
      <form className="slack-token" onSubmit={submit}>
        <input
          type="password"
          aria-label="User OAuth Token"
          placeholder="xoxp-…"
          autoComplete="off"
          value={token}
          onChange={(event) => setToken(event.target.value)}
        />
        <button disabled={busy || token.trim() === ""}>{busy ? "확인 중…" : "연결"}</button>
      </form>
    </details>
  );
}
