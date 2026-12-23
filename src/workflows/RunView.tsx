import { invoke } from "@tauri-apps/api/core";
import { type FormEvent, useState } from "react";
import { useShown } from "../inbox/store.ts";
import { duration, fetchFrom, type MissionSummary, missionStatus } from "../panes/agents-model.ts";
import { withoutScheduleTag } from "../panes/schedules-model.ts";
import { usePolling } from "../polling.ts";
import { STATE_NAMES } from "../states.ts";
import { Graph } from "./Graph.tsx";
import { countPhases, type FlowNode, phaseOf, type Question, type RunDetail, type Workflow } from "./model.ts";
import { NodeResult } from "./NodeResult.tsx";
import { QuestionForm } from "./QuestionForm.tsx";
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
  onShowChanges?(folder: string): void;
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
      {error && <p className="flow-error" role="alert">{error}</p>}
    </form>
  );
  return (
    <div className="flow-run">
      {runs.length > 0 && (
        <div className="flow-row">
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
          workflow={workflow.id}
          visible={visible}
          questions={questions.filter((question) => question.target_id === run)}
          who={props.who}
          onAnswered={props.onAnswered}
          onShowChanges={props.onShowChanges}
          notify={notify}
        />
      ) : (
        <p className="flow-empty">아직 실행한 적이 없습니다.</p>
      )}
    </div>
  );
}

interface RunProps extends Pick<RunViewProps, "visible" | "questions" | "who" | "onAnswered" | "onShowChanges" | "notify"> {
  id: string;
  workflow: string;
}

function Run({ id, workflow, visible, questions, who, onAnswered, onShowChanges, notify }: RunProps) {
  const [detail, setDetail] = useState<RunDetail | null>(null);
  const [graph, setGraph] = useState<Workflow | null>(null);
  const [picked, setPicked] = useState<string | null>(null);
  const [error, setError] = useState("");
  const finished = detail !== null && detail.mission.finished_at !== null;
  useShown(id, visible);

  usePolling(visible && !(finished && graph), id, async (isCurrent) => {
    try {
      const next = await invoke<RunDetail>("evoroute_mission", { id });
      const drawn = graph ?? (await invoke<Workflow>("workflow_drawn", { id: workflow, version: next.mission.workflow_ver }));
      if (!isCurrent()) return;
      setDetail(next);
      setGraph(drawn);
      setError("");
    } catch (cause) {
      if (isCurrent()) setError(String(cause));
    }
  });

  if (!detail || !graph) return <p className="flow-empty">{error || "불러오는 중입니다…"}</p>;
  const { mission, steps } = detail;
  const phase = (node: FlowNode) => phaseOf(steps.find((step) => step.step_id === node.id) ?? { status: "pending" }, mission);
  // Until the user picks one: what needs them, what stopped, what runs, or else the last result.
  const main =
    ["feedback", "failed", "running"].map((wanted) => graph.nodes.find((node) => phase(node) === wanted)).find(Boolean) ??
    graph.nodes.find((node) => node.id === steps.at(-1)?.step_id);
  const selected = graph.nodes.find((node) => node.id === (picked ?? main?.id));
  const names = new Map(graph.nodes.map((node) => [node.id, node.name]));

  const cancel = async () => {
    try {
      await invoke("evoroute_cancel", { id });
    } catch (cause) {
      notify(String(cause));
    }
  };
  const copyCommand = async () => {
    await navigator.clipboard.writeText(fetchFrom(mission.workspace!, id));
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
        {!finished && (
          <button onClick={cancel} disabled={mission.cancel_requested_at !== null}>
            취소
          </button>
        )}
        {finished && mission.workspace && <button onClick={copyCommand}>변경 가져오는 명령 복사</button>}
      </div>
      {error && <p className="flow-error" role="alert">{error}</p>}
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
              onCopied={() => notify("복사했습니다.")}
              onShowChanges={onShowChanges}
            />
          )}
        </aside>
      </div>
    </>
  );
}
