import { invoke } from "@tauri-apps/api/core";
import { type FormEvent, useEffect, useRef, useState } from "react";
import { definePane, type PaneProps } from "../pane.ts";
import {
  type Agent,
  AGENT_NAMES,
  type AgentHealth,
  type AttemptDetail,
  changedClone,
  describeLog,
  duration,
  type EngineStatus,
  failureName,
  fetchCommand,
  type MissionDetail,
  type MissionSummary,
  type Mode,
  statusName,
} from "./agents-model.ts";
import "./agents.css";

const POLL_MS = 2000;

interface Params {
  selected: string;
  mode: Mode;
  agent: Agent;
  folder: string;
  prompt: string;
}

type Props = PaneProps<Params>;

/** Calls `load` now and then every two seconds, one call at a time, while `active`. */
function usePolling(active: boolean, key: string, load: (isCurrent: () => boolean) => Promise<void>): void {
  const latest = useRef(load);
  latest.current = load;
  useEffect(() => {
    if (!active) return;
    let current = true;
    let timer: number | undefined;
    const tick = async () => {
      await latest.current(() => current);
      if (current) timer = window.setTimeout(tick, POLL_MS);
    };
    void tick();
    return () => {
      current = false;
      window.clearTimeout(timer);
    };
  }, [active, key]);
}

function AgentsPane({ space, visible, params, setParams, open, notify }: Props) {
  const [engine, setEngine] = useState<EngineStatus | null>(null);
  const [missions, setMissions] = useState<MissionSummary[]>([]);
  const [blocked, setBlocked] = useState<string[]>([]);
  const [error, setError] = useState("");
  const [refresh, setRefresh] = useState(0);
  const running = engine?.state === "running";

  const connect = async () => {
    setEngine(null);
    setError("");
    try {
      setEngine(await invoke<EngineStatus>("evoroute_start"));
    } catch (cause) {
      setError(String(cause));
    }
  };
  useEffect(() => void connect(), []);

  usePolling(running && visible, String(refresh), async (isCurrent) => {
    try {
      const [answer, health] = await Promise.all([
        invoke<{ missions: MissionSummary[] }>("evoroute_missions"),
        invoke<{ agents: AgentHealth[] }>("evoroute_agents"),
      ]);
      if (!isCurrent()) return;
      setMissions(answer.missions);
      setBlocked(health.agents.filter((row) => row.model === "*" && row.state === "unavailable").map((row) => row.agent));
      setError("");
    } catch (cause) {
      if (isCurrent()) setError(String(cause));
    }
  });

  if (!running || error) {
    return (
      <div className="agents agents-offline">
        <p role="status">{error || engineMessage(engine)}</p>
        {(error || engine) && <button onClick={connect}>다시 연결</button>}
      </div>
    );
  }
  return (
    <div className="agents">
      <div className="agents-side">
        <JobForm
          space={space}
          params={params}
          setParams={setParams}
          onSubmitted={(id) => {
            setParams({ selected: id, prompt: "" });
            setRefresh((count) => count + 1);
          }}
        />
        {blocked.map((agent) => (
          <BlockedAgent key={agent} agent={agent} notify={notify} onChecked={() => setRefresh((count) => count + 1)} />
        ))}
        <ul className="agents-list" aria-label="맡긴 작업">
          {missions.map((mission) => (
            <li key={mission.id}>
              <button aria-pressed={mission.id === params.selected} onClick={() => setParams({ selected: mission.id })}>
                <span className="agents-title">{mission.title ?? mission.id}</span>
                <span className="agents-meta">
                  <StatusBadge mission={mission} />
                  {mission.agents.map((agent) => AGENT_NAMES[agent] ?? agent).join(", ")}{" "}
                  {duration(mission.started_at, mission.finished_at, Date.now())}
                </span>
              </button>
            </li>
          ))}
          {missions.length === 0 && <li className="agents-empty">아직 맡긴 작업이 없습니다.</li>}
        </ul>
      </div>
      {params.selected ? (
        <MissionView key={params.selected} id={params.selected} visible={visible} open={open} notify={notify} />
      ) : (
        <p className="agents-empty">작업을 고르면 진행 상황과 결과가 보입니다.</p>
      )}
    </div>
  );
}

function engineMessage(engine: EngineStatus | null): string {
  if (engine === null) return "Evoroute에 연결하고 있습니다…";
  if (engine.state === "outdated") return `Evoroute ${engine.version || "(버전 모름)"}는 너무 오래된 버전입니다. 업데이트한 뒤 다시 연결해 주세요.`;
  if (engine.state === "stopped") return `${engine.address}에서 Evoroute가 응답하지 않습니다. SSH 연결과 Evoroute 실행 상태를 확인해 주세요.`;
  return "";
}

/** Evoroute gives an agent that was signed out no work until it has been checked again. */
function BlockedAgent({ agent, notify, onChecked }: { agent: string; notify: Props["notify"]; onChecked(): void }) {
  const [checking, setChecking] = useState(false);
  const name = AGENT_NAMES[agent] ?? agent;

  const check = async () => {
    setChecking(true);
    try {
      const { state } = await invoke<{ state: string }>("evoroute_probe", { agent });
      notify(state === "unavailable" ? `${name}를 아직 쓸 수 없습니다. 이 창의 터미널에서 로그인했는지 확인해 주세요.` : "");
      onChecked();
    } catch (cause) {
      notify(String(cause));
    } finally {
      setChecking(false);
    }
  };
  return (
    <div className="agents-row agents-blocked">
      <span>{name}: 이 창의 터미널에서 로그인해 주세요.</span>
      <button onClick={check} disabled={checking}>
        {checking ? "확인 중…" : "다시 확인"}
      </button>
    </div>
  );
}

function StatusBadge({ mission }: { mission: MissionSummary | MissionDetail["mission"] }) {
  return (
    <span className="agents-status" data-status={mission.status}>
      {statusName(mission)}
    </span>
  );
}

function JobForm({ space, params, setParams, onSubmitted }: Pick<Props, "space" | "params" | "setParams"> & { onSubmitted(id: string): void }) {
  const [prompt, setPrompt] = useState(params.prompt ?? "");
  const [folder, setFolder] = useState(params.folder ?? space.root);
  const [error, setError] = useState("");
  const [sending, setSending] = useState(false);
  const mode = params.mode ?? "ask";
  const codexAllowed = mode === "change" && space.id === "personal";
  const agyAllowed = space.id === "personal";
  const refused = (params.agent === "codex" && !codexAllowed) || (params.agent === "agy" && !agyAllowed);
  const agent = refused ? "auto" : (params.agent ?? "auto");

  const submit = async (event: FormEvent) => {
    event.preventDefault();
    setSending(true);
    setError("");
    try {
      const { id } = await invoke<{ id: string }>("evoroute_submit", { job: { mode, agent, folder: folder.trim(), prompt } });
      setPrompt("");
      onSubmitted(id);
    } catch (cause) {
      setError(String(cause));
    } finally {
      setSending(false);
    }
  };

  return (
    <form className="agents-form" onSubmit={submit}>
      <textarea
        aria-label="맡길 일"
        placeholder="맡길 일을 적어 주세요"
        rows={4}
        value={prompt}
        onChange={(event) => setPrompt(event.target.value)}
        onBlur={() => setParams({ prompt })}
      />
      <input
        aria-label="작업할 폴더"
        value={folder}
        spellCheck={false}
        onChange={(event) => setFolder(event.target.value)}
        onBlur={() => setParams({ folder })}
      />
      <div className="agents-row">
        <select aria-label="작업 방식" value={mode} onChange={(event) => setParams({ mode: event.target.value as Mode })}>
          <option value="ask">읽고 답하기</option>
          <option value="change">복제본에서 수정</option>
        </select>
        <select aria-label="에이전트" value={agent} onChange={(event) => setParams({ agent: event.target.value as Agent })}>
          <option value="auto">자동 선택</option>
          <option value="claude">Claude Code</option>
          {codexAllowed && <option value="codex">Codex</option>}
          {agyAllowed && <option value="agy">Antigravity</option>}
        </select>
        <button disabled={sending || prompt.trim() === "" || folder.trim() === ""}>맡기기</button>
      </div>
      {error && <p className="agents-error" role="alert">{error}</p>}
    </form>
  );
}

function MissionView({ id, visible, open, notify }: { id: string } & Pick<Props, "visible" | "open" | "notify">) {
  const [detail, setDetail] = useState<MissionDetail | null>(null);
  const [result, setResult] = useState<AttemptDetail | null>(null);
  const [log, setLog] = useState("");
  const [error, setError] = useState("");
  const [canceling, setCanceling] = useState(false);
  const finished = detail !== null && detail.mission.finished_at !== null;

  usePolling(visible && !finished, id, async (isCurrent) => {
    try {
      const next = await invoke<MissionDetail>("evoroute_mission", { id });
      const attempt = next.steps.at(-1)?.attempts.at(-1);
      const [tail, answer] = attempt
        ? await Promise.all([
            invoke<{ text: string | null }>("evoroute_log", { id: attempt.id }),
            next.mission.finished_at === null ? null : invoke<AttemptDetail>("evoroute_attempt", { id: attempt.id }),
          ])
        : [null, null];
      if (!isCurrent()) return;
      setLog(describeLog(tail?.text ?? ""));
      setResult(answer);
      setDetail(next);
      setError("");
    } catch (cause) {
      if (isCurrent()) setError(String(cause));
    }
  });

  if (!detail) return <p className="agents-empty">{error || "불러오는 중입니다…"}</p>;
  const { mission, steps } = detail;
  const attempts = steps.flatMap((step) => step.attempts);
  const clone = changedClone(detail);
  const command = fetchCommand(detail);

  const cancel = async () => {
    setCanceling(true);
    try {
      await invoke("evoroute_cancel", { id });
    } catch (cause) {
      notify(String(cause));
    } finally {
      setCanceling(false);
    }
  };
  const copy = async (text: string) => {
    await navigator.clipboard.writeText(text);
    notify("복사했습니다.");
  };

  return (
    <section className="agents-detail" aria-label="작업 내용">
      <div className="agents-row">
        <StatusBadge mission={mission} />
        <span>{duration(mission.started_at, mission.finished_at, Date.now())}</span>
        {!finished && (
          <button onClick={cancel} disabled={canceling || mission.cancel_requested_at !== null}>
            취소
          </button>
        )}
        {clone && <button onClick={() => open("changes", { folder: clone })}>변경 보기</button>}
      </div>
      {error && <p className="agents-error" role="alert">{error}</p>}
      <p className="agents-prompt">{mission.inputs.prompt}</p>
      <p className="agents-meta">{mission.inputs.folder}</p>
      {mission.status === "failed" && attempts.length === 0 && <p className="agents-error">지금 일을 맡을 수 있는 에이전트가 없었습니다.</p>}
      <ol className="agents-attempts">
        {attempts.map((attempt) => (
          <li key={attempt.id}>
            {AGENT_NAMES[attempt.agent] ?? attempt.agent} {attempt.model_resolved}{" "}
            {duration(attempt.started_at, attempt.finished_at, Date.now())}
            {attempt.fail_class && <span className="agents-error"> {failureName(attempt.fail_class)}</span>}
          </li>
        ))}
      </ol>
      {result?.final_output?.text && (
        <>
          <h3>
            결과 <button onClick={() => copy(result.final_output?.text ?? "")}>복사</button>
          </h3>
          <pre>{result.final_output.text}</pre>
          {result.final_output.truncated && <p className="agents-meta">길어서 앞부분만 보입니다.</p>}
        </>
      )}
      {command && (
        <>
          <h3>
            원래 저장소로 가져와 보는 명령 <button onClick={() => copy(command)}>복사</button>
          </h3>
          <pre>{command}</pre>
        </>
      )}
      {log && (
        <details open={!finished}>
          <summary>진행 기록</summary>
          <pre>{log}</pre>
        </details>
      )}
    </section>
  );
}

/** The host is what the narrow layout measures. */
function AgentsHost(props: Props) {
  return (
    <div className="agents-host">
      <AgentsPane {...props} />
    </div>
  );
}

export default definePane<Params>({ title: "에이전트 작업", area: "main", component: AgentsHost });
