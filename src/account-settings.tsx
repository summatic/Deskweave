import { Channel, invoke } from "@tauri-apps/api/core";
import { type FormEvent, useEffect, useRef, useState } from "react";
import { type AgentId, agentsOf } from "./accounts.ts";
import { coreText } from "./language.ts";
import type { SpaceInfo } from "./pane.ts";
import type { Accounts } from "./use-accounts.ts";

/** Mirrors `Connections` in src-tauri/src/accounts.rs. */
interface Connections {
  antigravity: { state: "blocked" | "missing" | "signedOut" } | { state: "signedIn"; account: string | null };
  shared: AgentId[];
}

/** Mirrors src-tauri/src/login.rs. */
type LoginEvent =
  | { type: "link"; url: string; needsCode: boolean }
  | { type: "browser" }
  | { type: "done" }
  | { type: "failed"; message: string };

type Step = { type: "starting" } | Extract<LoginEvent, { type: "link" | "browser" }>;

interface Row {
  id: AgentId;
  name: string;
  state: "checking" | "missing" | "blocked" | "signedOut" | "signedIn" | "unknown";
  /** The account, or what is wrong. */
  detail?: string;
}

const NAMES: Record<AgentId, string> = {
  claude: "Claude Code",
  codex: "Codex",
  antigravity: "Antigravity",
};

const STATES: Record<Row["state"], string> = {
  checking: "확인하는 중…",
  missing: "이 Mac에 설치되어 있지 않습니다",
  blocked: "Mac 한 대에 로그인을 하나만 저장해서 이 창에서는 막아 두었습니다",
  signedOut: "연결 안 됨",
  signedIn: "연결됨",
  unknown: "계정을 확인하지 못했습니다",
};

/** Connects this window's agents to their accounts, without a terminal. */
export function AccountSettings({ space, accounts }: { space: SpaceInfo; accounts: Accounts }) {
  const { status, checkedAt, check } = accounts;
  const [connections, setConnections] = useState<Connections>();
  const [error, setError] = useState("");

  // After every check, because a new sign-in can change them.
  useEffect(() => {
    let left = false;
    invoke<Connections>("account_connections").then(
      (next) => {
        if (left) return;
        setConnections(next);
        setError("");
      },
      (reason) => !left && setError(String(reason)),
    );
    return () => {
      left = true;
    };
  }, [checkedAt]);

  const rows = [...agentRows(accounts), antigravityRow(connections, error)];
  return (
    <section>
      <h3>계정 · {space.title} 창에만 적용됩니다</h3>
      {rows.map((row) => (
        <AgentRow
          key={row.id}
          row={row}
          space={space}
          shared={row.state === "signedIn" && Boolean(connections?.shared.includes(row.id))}
          onChange={check}
        />
      ))}
      {status?.warnings.map((warning) => (
        <p key={warning} className="error">
          {warning}
        </p>
      ))}
      {[accounts.error, error].filter(Boolean).map((message) => (
        <p key={message} className="error">
          {message}
        </p>
      ))}
    </section>
  );
}

function agentRows({ status, error }: Accounts): Row[] {
  const agents = status && agentsOf(status);
  return (["claude", "codex"] as const).map((id) => {
    const row = { id, name: NAMES[id] };
    if (!agents) return { ...row, state: error ? "unknown" : "checking" };
    const agent = agents.find((agent) => agent.id === id);
    if (!agent) return { ...row, state: "missing" };
    if (agent.signedIn) {
      const { account, organization, plan } = agent;
      return { ...row, state: "signedIn", detail: [account, organization, plan].filter(Boolean).join(" · ") };
    }
    return { ...row, state: agent.problem ? "unknown" : "signedOut" };
  });
}

function antigravityRow(connections: Connections | undefined, error: string): Row {
  const row = { id: "antigravity", name: NAMES.antigravity } as const;
  if (!connections) return { ...row, state: error ? "unknown" : "checking" };
  const { antigravity } = connections;
  if (antigravity.state !== "signedIn") return { ...row, state: antigravity.state };
  return { ...row, state: "signedIn", detail: antigravity.account ?? undefined };
}

interface AgentRowProps {
  row: Row;
  space: SpaceInfo;
  /** The other window uses the same account. */
  shared: boolean;
  onChange(): Promise<void>;
}

function AgentRow({ row: { id, name, state, detail }, space, shared, onChange }: AgentRowProps) {
  const [step, setStep] = useState<Step>();
  const [error, setError] = useState("");
  const [asking, setAsking] = useState(false);
  const [busy, setBusy] = useState(false);
  /** Events of an earlier sign-in can still arrive after it was cancelled. */
  const attempt = useRef(0);
  const pending = useRef(false);

  const cancel = () => {
    attempt.current++;
    setStep(undefined);
    if (!pending.current) return;
    pending.current = false;
    invoke("cancel_login", { agent: id }).catch((reason) => setError(String(reason)));
  };
  useEffect(() => cancel, []);

  /** Keeps the buttons off until the new state is on the screen. */
  async function refresh() {
    setBusy(true);
    await onChange();
    setBusy(false);
  }

  async function connect() {
    const current = ++attempt.current;
    pending.current = true;
    setError("");
    setAsking(false);
    setStep({ type: "starting" });
    const finish = (message: string) => {
      pending.current = false;
      setStep(undefined);
      setError(message);
    };
    const onEvent = new Channel<LoginEvent>();
    onEvent.onmessage = (event) => {
      if (current !== attempt.current) return;
      if (event.type === "failed") {
        finish(coreText(event.message));
      } else if (event.type === "done") {
        finish("");
        void refresh();
      } else {
        setStep(event);
      }
    };
    try {
      await invoke("start_login", { agent: id, onEvent });
    } catch (reason) {
      if (current === attempt.current) finish(String(reason));
    }
  }

  async function disconnect() {
    setAsking(false);
    setError("");
    setBusy(true);
    try {
      await invoke("logout", { agent: id });
    } catch (reason) {
      setError(String(reason));
    }
    await refresh();
  }

  const signedIn = state === "signedIn";
  const canConnect = signedIn || state === "signedOut" || state === "unknown";
  return (
    <div className="account-row">
      <div className="account-head">
        <div className="account-name">
          <strong>{name}</strong>
          <span className={signedIn ? undefined : "muted"}>{detail || STATES[state]}</span>
        </div>
        {canConnect && !step && !asking && (
          <>
            {signedIn && (
              <button disabled={busy} onClick={() => setAsking(true)}>
                연결 끊기
              </button>
            )}
            <button className={signedIn ? undefined : "primary"} disabled={busy} onClick={connect}>
              {signedIn ? "계정 바꾸기" : "연결"}
            </button>
          </>
        )}
      </div>
      {shared && <p className="error">다른 창과 같은 계정입니다. 계정을 나누려면 계정 바꾸기를 누르세요.</p>}
      {asking && (
        <div className="account-step">
          <p>
            {id === "antigravity"
              ? "Deskweave 밖에서 쓰는 Antigravity까지 이 Mac 전체에서 로그아웃됩니다."
              : `${space.title} 창의 ${name}에서 로그아웃합니다. 실행 중인 작업이 멈출 수 있습니다.`}
          </p>
          <div className="account-buttons">
            <button onClick={disconnect}>연결 끊기</button>
            <button onClick={() => setAsking(false)}>취소</button>
          </div>
        </div>
      )}
      {step && <LoginStep id={id} step={step} space={space} onCancel={cancel} />}
      {error && (
        <p className="error" role="alert">
          {error}
        </p>
      )}
    </div>
  );
}

interface LoginStepProps {
  id: AgentId;
  step: Step;
  space: SpaceInfo;
  onCancel(): void;
}

function LoginStep({ id, step, space, onCancel }: LoginStepProps) {
  const [message, setMessage] = useState("");
  const [code, setCode] = useState("");
  const show = (action: Promise<unknown>, done: string) =>
    action.then(
      () => setMessage(done),
      (reason) => setMessage(String(reason)),
    );
  const waiting = "브라우저에서 로그인을 마치면 여기에 계정이 나옵니다.";

  function submit(event: FormEvent) {
    event.preventDefault();
    void show(invoke("send_login_code", { agent: id, code }), "코드를 확인하고 있습니다…");
  }

  return (
    <div className="account-step" role="status">
      {step.type === "starting" && <p>로그인 페이지를 준비하고 있습니다…</p>}
      {step.type === "browser" && <p>브라우저를 열었습니다. {waiting}</p>}
      {step.type === "link" && (
        <p>
          <strong>{space.title} 계정</strong>으로 로그인하세요. 브라우저에 다른 계정이 로그인되어 있으면
          링크를 복사해 시크릿 창에서 여세요.
        </p>
      )}
      <div className="account-buttons">
        {step.type === "link" && (
          <>
            <button className="primary" onClick={() => show(invoke("open_link", { url: step.url }), waiting)}>
              브라우저에서 열기
            </button>
            <button
              onClick={() =>
                show(navigator.clipboard.writeText(step.url), `링크를 복사했습니다. ${waiting}`)
              }
            >
              링크 복사
            </button>
          </>
        )}
        <button onClick={onCancel}>취소</button>
      </div>
      {step.type === "link" && step.needsCode && (
        <form className="account-code" onSubmit={submit}>
          <input
            aria-label="로그인 코드"
            placeholder="브라우저에 나온 코드"
            autoComplete="off"
            value={code}
            onChange={(event) => setCode(event.target.value)}
          />
          <button disabled={code.trim() === ""}>코드로 로그인</button>
        </form>
      )}
      {message && <p className="muted">{message}</p>}
    </div>
  );
}
