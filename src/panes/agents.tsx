import { invoke } from "@tauri-apps/api/core";
import { type FormEvent, useEffect, useState } from "react";
import { definePane, type PaneProps } from "../pane.ts";
import { useShown } from "../inbox/store.ts";
import { ActivityLog } from "../activity/ActivityLog.tsx";
import { TokensUsed } from "../activity/TokensUsed.tsx";
import { useTokens } from "../activity/use-tokens.ts";
import { usePolling } from "../polling.ts";
import { Prose } from "../prose.tsx";
import {
  type Agent,
  AGENT_NAMES,
  type AgentHealth,
  type AttemptDetail,
  changedClone,
  duration,
  engineMessage,
  type EngineStatus,
  failureName,
  fetchCommand,
  type MissionDetail,
  type MissionSummary,
  missionState,
  missionStatus,
  type Mode,
} from "./agents-model.ts";
import { withoutScheduleTag } from "./schedules-model.ts";
import { StateMark } from "../state.tsx";
import { ModelSelect } from "../workflows/ModelSelect.tsx";
import "./agents.css";

interface Params {
  selected: string;
  mode: Mode;
  agent: Agent;
  model: string;
  folder: string;
  prompt: string;
}

type Props = PaneProps<Params>;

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
        <p className={error ? "error" : undefined} role="status">{error || engineMessage(engine)}</p>
        {(error || engine) && <button onClick={connect}>다시 연결</button>}
      </div>
    );
  }
  return (
    <div className="agents">
      <nav className="agents-side" aria-label="맡긴 작업">
        <button aria-pressed={!params.selected} onClick={() => setParams({ selected: "" })}>
          새 작업 맡기기
        </button>
        <ul className="agents-list">
          {missions.map((mission) => (
            <li key={mission.id}>
              <button className="quiet row" aria-pressed={mission.id === params.selected} onClick={() => setParams({ selected: mission.id })}>
                <StateMark state={missionState(mission.status)} />
                <span className="agents-title">{withoutScheduleTag(mission.title ?? mission.id)}</span>
                <small className="muted">
                  {[missionStatus(mission), mission.agents.map((agent) => AGENT_NAMES[agent] ?? agent).join(", "), duration(mission.started_at, mission.finished_at, Date.now())]
                    .filter(Boolean)
                    .join(" · ")}
                </small>
              </button>
            </li>
          ))}
          {missions.length === 0 && <li className="muted agents-none">아직 맡긴 작업이 없습니다.</li>}
        </ul>
      </nav>
      <div className="agents-main">
        {blocked.map((agent) => (
          <BlockedAgent key={agent} agent={agent} notify={notify} onChecked={() => setRefresh((count) => count + 1)} />
        ))}
        {params.selected ? (
          <MissionView key={params.selected} id={params.selected} visible={visible} open={open} notify={notify} />
        ) : (
          <JobForm
            space={space}
            params={params}
            setParams={setParams}
            onSubmitted={(id) => {
              setParams({ selected: id, prompt: "" });
              setRefresh((count) => count + 1);
            }}
          />
        )}
      </div>
    </div>
  );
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
    <div className="agents-row note agents-blocked">
      <span>{name}: 이 창의 터미널에서 로그인해 주세요.</span>
      <button onClick={check} disabled={checking}>
        {checking ? "확인 중…" : "다시 확인"}
      </button>
    </div>
  );
}

function StatusBadge({ mission }: { mission: MissionSummary | MissionDetail["mission"] }) {
  return (
    <span className="state" data-state={missionState(mission.status)}>
      {missionStatus(mission)}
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
  const model = agent === "auto" ? "" : (params.model ?? "");

  const submit = async (event: FormEvent) => {
    event.preventDefault();
    setSending(true);
    setError("");
    try {
      const { id } = await invoke<{ id: string }>("evoroute_submit", { job: { mode, agent, model: model.trim(), folder: folder.trim(), prompt } });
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
      <label>
        맡길 일
        <textarea
          placeholder="예: 쓰지 않는 의존성을 찾아 이유와 함께 알려 주세요"
          rows={5}
          value={prompt}
          onChange={(event) => setPrompt(event.target.value)}
          onBlur={() => setParams({ prompt })}
        />
      </label>
      <label>
        작업할 폴더
        <input
          value={folder}
          spellCheck={false}
          onChange={(event) => setFolder(event.target.value)}
          onBlur={() => setParams({ folder })}
        />
      </label>
      <div className="agents-row agents-choices">
        <label>
          방식
          <select value={mode} onChange={(event) => setParams({ mode: event.target.value as Mode })}>
            <option value="ask">읽고 답하기</option>
            <option value="change">복제본에서 수정</option>
          </select>
        </label>
        <label>
          에이전트
          <select value={agent} onChange={(event) => setParams({ agent: event.target.value as Agent, model: "" })}>
            <option value="auto">자동 선택</option>
            <option value="claude">Claude Code</option>
            {codexAllowed && <option value="codex">Codex</option>}
            {agyAllowed && <option value="agy">Antigravity</option>}
          </select>
        </label>
        {agent !== "auto" && (
          <ModelSelect key={agent} label="모델" agent={agent} model={model} onChange={(next) => setParams({ model: next })} />
        )}
      </div>
      <div>
        <button disabled={sending || prompt.trim() === "" || folder.trim() === ""}>맡기기</button>
      </div>
      {error && <p className="error" role="alert">{error}</p>}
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
  useShown(id, visible);
  const attempts = detail?.steps.flatMap((step) => step.attempts) ?? [];
  const tokens = useTokens(attempts, visible);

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
      setLog(tail?.text ?? "");
      setResult(answer);
      setDetail(next);
      setError("");
    } catch (cause) {
      if (isCurrent()) setError(String(cause));
    }
  });

  if (!detail) return <p className={error ? "empty error" : "empty"}>{error || "불러오는 중입니다…"}</p>;
  const { mission } = detail;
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
      <header className="bar">
        <StatusBadge mission={mission} />
        <span className="agents-time">{duration(mission.started_at, mission.finished_at, Date.now())}</span>
        {!finished && (
          <button onClick={cancel} disabled={canceling || mission.cancel_requested_at !== null}>
            취소
          </button>
        )}
        {clone && <button onClick={() => open("changes", { folder: clone, node: undefined })}>변경 보기</button>}
      </header>
      <div className="agents-text">
        {error && <p className="error" role="alert">{error}</p>}
        <p className="agents-prompt">{mission.inputs.prompt}</p>
        {mission.status === "failed" && attempts.length === 0 && <p className="error">지금 일을 맡을 수 있는 에이전트가 없었습니다.</p>}
        {result?.final_output?.text && (
          <>
            <h3 className="agents-row">
              <span>결과</span>
              <button className="quiet" onClick={() => copy(result.final_output?.text ?? "")}>복사</button>
            </h3>
            <Prose text={result.final_output.text} />
            {result.final_output.truncated && <p className="muted">길어서 앞부분만 보입니다.</p>}
          </>
        )}
        {command && (
          <>
            <h3 className="agents-row">
              <span>원래 저장소로 가져와 보는 명령</span>
              <button className="quiet" onClick={() => copy(command)}>복사</button>
            </h3>
            <pre className="code">{command}</pre>
          </>
        )}
        <ActivityLog log={log} ended={finished} />
        <p className="muted">{mission.inputs.folder}</p>
        <ol className="agents-attempts">
          {attempts.map((attempt) => (
            <li key={attempt.id}>
              {AGENT_NAMES[attempt.agent] ?? attempt.agent} {attempt.model_resolved}{" "}
              {duration(attempt.started_at, attempt.finished_at, Date.now())}
              <TokensUsed tokens={tokens.get(attempt.id)} />
              {attempt.fail_class && <span className="error"> {failureName(attempt.fail_class)}</span>}
            </li>
          ))}
        </ol>
      </div>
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

export default definePane<Params>({ title: "에이전트 작업", component: AgentsHost });
