import { invoke } from "@tauri-apps/api/core";
import { type FormEvent, useState } from "react";
import { RunTimes } from "../activity/RunTimes.tsx";
import { useShown } from "../inbox/store.ts";
import { duration, fetchFrom, type MissionSummary, missionStatus } from "../panes/agents-model.ts";
import { withoutScheduleTag } from "../panes/schedules-model.ts";
import { usePolling } from "../polling.ts";
import { STATE_NAMES } from "../states.ts";
import { Graph } from "./Graph.tsx";
import { countPhases, type FlowNode, phaseOf, type Question, type RunDetail, type Workflow } from "./model.ts";
import { NodeResult } from "./NodeResult.tsx";
import { QuestionForm } from "./QuestionForm.tsx";
import { ReviewForm } from "./ReviewForm.tsx";
import "../state.css";

interface RunViewProps {
  workflow: Workflow;
  root: string;
  visible: boolean;
  run: string;
  folder: string;
  prompt: string;
  questions: Question[];
  who(node: FlowNode): string;
  onChange(change: { run?: string; folder?: string; prompt?: string }): void;
  /** Saves first. Resolves to false if the workflow is not ready. */
  onBeforeRun(): Promise<boolean>;
  onAnswered(): void;
  onShowChanges?(folder: string, node?: FlowNode): void;
  notify(message: string): void;
}

/** Starts the workflow and shows its runs. */
export function RunView(props: RunViewProps) {
  const { workflow, visible, run, questions, onChange, notify } = props;
  const [runs, setRuns] = useState<MissionSummary[]>([]);
  const [folder, setFolder] = useState(props.folder || props.root);
  const [prompt, setPrompt] = useState(props.prompt);
  const [error, setError] = useState("");
  const [starting, setStarting] = useState(false);
  /** Whether the form for a new run is open. Before the first run it always is. */
  const [starts, setStarts] = useState(false);

  usePolling(visible, `${workflow.id} ${run}`, async (isCurrent) => {
    try {
      const { missions } = await invoke<{ missions: MissionSummary[] }>("workflow_runs", { id: workflow.id });
      if (!isCurrent()) return;
      setRuns(missions);
      if (!run && missions.length > 0) onChange({ run: missions[0].id });
    } catch (cause) {
      if (isCurrent()) setError(String(cause));
    }
  });

  const start = async (event: FormEvent) => {
    event.preventDefault();
    setStarting(true);
    setError("");
    try {
      if (!(await props.onBeforeRun())) return;
      const { id } = await invoke<{ id: string }>("workflow_run", { id: workflow.id, folder: folder.trim(), prompt });
      onChange({ run: id });
      setStarts(false);
    } catch (cause) {
      setError(String(cause));
    } finally {
      setStarting(false);
    }
  };

  const form = (
    <form className="flow-start" onSubmit={start}>
      <textarea
        aria-label="전체 요청"
        placeholder="전체 요청 (선택). 모든 노드에 전달됩니다"
        rows={2}
        value={prompt}
        onChange={(event) => setPrompt(event.target.value)}
        onBlur={() => onChange({ prompt })}
      />
      <div className="flow-row">
        <input
          aria-label="작업할 폴더"
          value={folder}
          spellCheck={false}
          autoCapitalize="off"
          onChange={(event) => setFolder(event.target.value)}
          onBlur={() => onChange({ folder })}
        />
        <button disabled={starting || folder.trim() === ""}>{starting ? "시작하는 중…" : "실행"}</button>
      </div>
      {error && <p className="error" role="alert">{error}</p>}
    </form>
  );
  return (
    <div className="flow-run">
      {runs.length > 0 && (
        <div className="flow-row flow-runs">
          <select aria-label="지난 실행" value={run} onChange={(event) => onChange({ run: event.target.value })}>
            {!runs.some((other) => other.id === run) && <option value={run}>방금 시작한 실행</option>}
            {runs.map((other) => (
              <option key={other.id} value={other.id}>
                {missionStatus(other)} · {new Date(other.created_at).toLocaleString("ko-KR", { dateStyle: "short", timeStyle: "short" })} · {withoutScheduleTag(other.title ?? "")}
              </option>
            ))}
          </select>
          <button aria-pressed={starts} onClick={() => setStarts(!starts)}>
            새로 실행
          </button>
        </div>
      )}
      {(starts || runs.length === 0) && form}
      {run ? (
        <Run
          key={run}
          id={run}
          visible={visible}
          questions={questions.filter((question) => question.run === run)}
          who={props.who}
          onAnswered={props.onAnswered}
          onBeforeRun={props.onBeforeRun}
          onShowChanges={props.onShowChanges}
          notify={notify}
        />
      ) : (
        <p className="flow-empty">아직 실행한 적이 없습니다.</p>
      )}
    </div>
  );
}

interface RunProps extends Pick<RunViewProps, "visible" | "questions" | "who" | "onAnswered" | "onBeforeRun" | "onShowChanges" | "notify"> {
  id: string;
}

function Run({ id, visible, questions, who, onAnswered, onBeforeRun, onShowChanges, notify }: RunProps) {
  const [detail, setDetail] = useState<RunDetail | null>(null);
  /** Changes when the user carries the run on, so that it is looked at again. */
  const [turn, setTurn] = useState(0);
  const [resuming, setResuming] = useState(false);
  const [picked, setPicked] = useState<string | null>(null);
  const [error, setError] = useState("");
  const finished = detail !== null && detail.mission.finished_at !== null;
  useShown(id, visible);

  usePolling(visible && !finished, `${id} ${turn}`, async (isCurrent) => {
    try {
      const next = await invoke<RunDetail>("workflow_run_detail", { id });
      if (!isCurrent()) return;
      setDetail(next);
      setError("");
    } catch (cause) {
      if (isCurrent()) setError(String(cause));
    }
  });

  if (!detail) return <p className={error ? "flow-empty error" : "flow-empty"}>{error || "불러오는 중입니다…"}</p>;
  const { mission, steps, graph } = detail;
  const phase = (node: FlowNode) => phaseOf(steps.find((step) => step.step_id === node.id) ?? { status: "pending" }, mission);
  // Until the user picks one: what needs them, what stopped, what runs, or else the last result.
  const main =
    ["feedback", "failed", "running"].map((wanted) => graph.nodes.find((node) => phase(node) === wanted)).find(Boolean) ??
    graph.nodes.find((node) => node.id === steps.at(-1)?.step_id);
  const selected = graph.nodes.find((node) => node.id === (picked ?? main?.id));
  const names = new Map(graph.nodes.map((node) => [node.id, node.name]));

  const cancel = async () => {
    try {
      await invoke("evoroute_cancel", { id: mission.id });
    } catch (cause) {
      notify(String(cause));
    }
  };
  const carryOn = () => {
    setDetail(null);
    setTurn((count) => count + 1);
  };
  const resume = async () => {
    setResuming(true);
    try {
      if (!(await onBeforeRun())) return;
      await invoke("workflow_resume", { run: id });
      carryOn();
    } catch (cause) {
      notify(String(cause));
    } finally {
      setResuming(false);
    }
  };
  const pause = async () => {
    setResuming(true);
    try {
      if (mission.held_at && !(await onBeforeRun())) return;
      await invoke("workflow_pause", { run: id, paused: !mission.held_at });
      setTurn((count) => count + 1);
    } catch (cause) {
      notify(String(cause));
    } finally {
      setResuming(false);
    }
  };
  const step = steps.find((other) => other.step_id === selected?.id);
  const standsStill = mission.status === "waiting_review" || mission.status === "held";
  const goes = !finished && !standsStill;
  const copyCommand = async () => {
    await navigator.clipboard.writeText(fetchFrom(mission.workspace!, mission.workspace_run!));
    notify("원래 저장소에서 실행하면 바뀐 코드를 가져오는 명령을 복사했습니다.");
  };
  return (
    <>
      <div className="flow-row flow-status">
        <strong>{missionStatus(mission)}</strong>
        <span>{duration(mission.started_at, mission.finished_at, Date.now())}</span>
        {countPhases(detail).map(([name, count]) => (
          <span key={name} className="state" data-state={name}>
            {STATE_NAMES[name]} {count}
          </span>
        ))}
        {goes && (
          <button onClick={pause} disabled={resuming || mission.cancel_requested_at !== null} title="도는 노드는 끝까지 두고 새 노드를 시작하지 않습니다">
            {mission.held_at ? "계속" : "일시정지"}
          </button>
        )}
        {mission.held_at && mission.status !== "paused" && <span className="muted">도는 노드가 끝나면 멈춥니다.</span>}
        {goes && (
          <button onClick={cancel} disabled={mission.cancel_requested_at !== null}>
            취소
          </button>
        )}
        {mission.resumable && (
          <button onClick={resume} disabled={resuming} title="끝난 노드는 다시 실행하지 않습니다. 고친 할 일과 모델이 반영됩니다">
            {mission.status === "failed" ? "실패한 노드부터 다시" : "이어서 실행"}
          </button>
        )}
        {finished && mission.workspace && <button onClick={copyCommand}>변경 가져오는 명령 복사</button>}
      </div>
      {error && <p className="error" role="alert">{error}</p>}
      <div className="flow-canvas">
        <Graph nodes={graph.nodes} selected={selected?.id ?? ""} who={who} phase={phase} onSelect={(node) => setPicked(node || null)} />
        <aside>
          {questions.map((question) => (
            <QuestionForm key={question.id} question={question} from={names.get(question.payload.meta?.stepId ?? "")} onAnswered={onAnswered} />
          ))}
          {selected && (
            <NodeResult
              key={selected.id}
              node={selected}
              detail={detail}
              names={names}
              visible={visible}
              review={
                (step?.status === "waiting_review" || step?.status === "rejected") && (
                  <ReviewForm
                    key={step.attempts.at(-1)!.id}
                    run={id}
                    attempt={step.attempts.at(-1)!.id}
                    name={selected.name}
                    rejected={step.status === "rejected"}
                    blocked={goes ? "함께 도는 노드가 끝나면 정할 수 있습니다." : ""}
                    onBefore={onBeforeRun}
                    onDecided={carryOn}
                  />
                )
              }
              onCopied={() => notify("복사했습니다.")}
              onShowChanges={onShowChanges}
            />
          )}
          <RunTimes
            nodes={graph.nodes.map(({ id, name }) => ({ id, name, attempts: steps.find((step) => step.step_id === id)?.attempts ?? [] }))}
            selected={selected?.id}
            visible={visible}
            onSelect={setPicked}
          />
        </aside>
      </div>
    </>
  );
}
