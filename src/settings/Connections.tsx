import { invoke } from "@tauri-apps/api/core";
import { useCallback, useEffect, useState } from "react";
import { type BrowserView, stateText } from "../browser/model.ts";
import type { DriveStatus } from "../drive/model.ts";
import type { KakaoView } from "../kakao/model.ts";
import { type MachineView, STATE_TEXT } from "../machine/model.ts";
import type { SpaceInfo } from "../pane.ts";
import type { Settings as Slack } from "../slack/model.ts";

interface Found {
  connected: boolean;
  detail: string;
}

interface Service {
  /** The pane that connects and shows it. */
  pane: string;
  name: string;
  only?: string;
  look(): Promise<Found>;
  disconnect: [command: string, args?: Record<string, unknown>];
  /** What the user has to know before the end of it. */
  warning: string;
}

const OFF: Found = { connected: false, detail: "연결 안 됨" };

const SERVICES: Service[] = [
  {
    pane: "machine",
    name: "다른 컴퓨터 (SSH)",
    async look() {
      const { machine, state } = await invoke<MachineView>("machine_view");
      return machine ? { connected: true, detail: `${machine.host} · ${STATE_TEXT[state]}` } : OFF;
    },
    disconnect: ["machine_forget"],
    warning: "이 Mac과의 연결만 끊습니다. 그 컴퓨터의 터미널과 진행 중인 일은 계속됩니다.",
  },
  {
    pane: "github",
    name: "GitHub",
    async look() {
      const inbox = await invoke<{ state: string; login?: string }>("github_inbox");
      if (inbox.state === "ready") return { connected: true, detail: inbox.login ?? "" };
      return inbox.state === "expired" ? { connected: false, detail: "토큰이 만료됐습니다" } : OFF;
    },
    disconnect: ["github_disconnect"],
    warning: "이 Mac에 저장한 토큰을 지웁니다. GitHub에 만든 토큰은 남습니다.",
  },
  {
    pane: "brain",
    name: "Second brain 동기화",
    async look() {
      const remote = await invoke<string | null>("sync_status");
      if (!remote) return OFF;
      return { connected: true, detail: remote.replace("https://github.com/", "").replace(/\.git$/, "") };
    },
    disconnect: ["disconnect_sync"],
    warning: "동기화만 멈춥니다. 문서는 이 Mac의 폴더와 저장소에 그대로 남습니다.",
  },
  {
    pane: "slack",
    name: "Slack",
    async look() {
      const { team, enabled, sender } = await invoke<Slack>("slack_settings");
      if (team === null) return OFF;
      const reach = enabled ? (sender ? "읽기와 보내기" : "읽기만") : "꺼 둠";
      return { connected: true, detail: `${team} · ${reach}` };
    },
    disconnect: ["slack_disconnect"],
    warning: "토큰과 고른 채널, 봇 설정을 지웁니다.",
  },
  {
    pane: "drive",
    name: "Google Drive",
    async look() {
      const { account } = await invoke<DriveStatus>("drive_status");
      return account === null ? OFF : { connected: true, detail: account };
    },
    disconnect: ["drive_disconnect"],
    warning: "로그인과 저장한 클라이언트 값을 지웁니다.",
  },
  {
    pane: "browser",
    name: "에이전트의 브라우저",
    async look() {
      const state = stateText(await invoke<BrowserView>("browser_view"));
      return state === null ? { connected: false, detail: "꺼짐" } : { connected: true, detail: state };
    },
    disconnect: ["browser_switch", { on: false }],
    warning: "이 창의 에이전트가 브라우저를 쓰지 못하게 됩니다. 로그인한 사이트는 남아 있고, 다시 켜면 이어집니다.",
  },
  {
    pane: "kakao",
    name: "카카오톡",
    only: "personal",
    async look() {
      const { enabled, rooms, problem } = await invoke<KakaoView>("kakao_view");
      if (!enabled) return { connected: false, detail: "꺼짐" };
      return { connected: true, detail: problem ?? `방 ${rooms.length}개` };
    },
    disconnect: ["kakao_enable", { enabled: false }],
    warning: "읽기와 보내기를 멈추고 가상 기기를 끕니다. 카카오톡 로그인은 가상 기기에 남습니다.",
  },
];

interface ConnectionsProps {
  space: SpaceInfo;
  visible: boolean;
  onOpen(kind: string): void;
}

/** What the window is connected to. Connecting takes explanations and forms, which each pane has. */
export function Connections({ space, visible, onOpen }: ConnectionsProps) {
  return (
    <section>
      <h3>연결 · {space.title} 창에만 적용됩니다</h3>
      {SERVICES.filter(({ only }) => !only || only === space.id).map((service) => (
        <Row key={service.pane} service={service} visible={visible} onOpen={() => onOpen(service.pane)} />
      ))}
    </section>
  );
}

function Row({ service, visible, onOpen }: { service: Service; visible: boolean; onOpen(): void }) {
  const [found, setFound] = useState<Found>();
  const [error, setError] = useState("");
  const [asking, setAsking] = useState(false);
  const [busy, setBusy] = useState(false);

  const look = useCallback(async () => {
    try {
      setFound(await service.look());
      setError("");
    } catch (reason) {
      setFound(undefined);
      setError(String(reason));
    }
  }, [service]);
  useEffect(() => {
    if (visible) void look();
  }, [visible, look]);

  const disconnect = async () => {
    setAsking(false);
    setBusy(true);
    let failure = "";
    try {
      await invoke(...service.disconnect);
    } catch (reason) {
      failure = String(reason);
    }
    await look();
    if (failure) setError(failure);
    setBusy(false);
  };

  return (
    <div className="account-row">
      <div className="account-head">
        <div className="account-name">
          <strong>{service.name}</strong>
          <span className={found?.connected ? undefined : "muted"}>
            {found?.detail ?? (error ? "확인하지 못했습니다" : "확인하는 중…")}
          </span>
        </div>
        {!asking && found?.connected && (
          <button disabled={busy} onClick={() => setAsking(true)}>
            연결 끊기
          </button>
        )}
        {!asking && (
          <button className={found && !found.connected ? "primary" : undefined} disabled={busy} onClick={onOpen}>
            {found && !found.connected ? "연결하러 가기" : "열기"}
          </button>
        )}
      </div>
      {asking && (
        <div className="account-step">
          <p>{service.warning}</p>
          <div className="account-buttons">
            <button onClick={disconnect}>연결 끊기</button>
            <button onClick={() => setAsking(false)}>취소</button>
          </div>
        </div>
      )}
      {error && (
        <p className="error" role="alert">
          {error}
        </p>
      )}
    </div>
  );
}
