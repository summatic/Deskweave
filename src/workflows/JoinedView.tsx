import { invoke } from "@tauri-apps/api/core";
import { type FormEvent, useEffect, useState } from "react";
import { useShown } from "../inbox/store.ts";
import { usePolling } from "../polling.ts";
import { MoreMenu } from "../popover.tsx";
import { StateName } from "../state.tsx";
import { Graph } from "./Graph.tsx";
import {
  addMember,
  connect,
  disconnect,
  type Joined,
  type JoinedRun,
  joinedPhase,
  joinedStatus,
  joinedWaitReason,
  removeNodes,
  type Workflow,
} from "./model.ts";
import "../state.css";

interface JoinedViewProps {
  joined: Joined;
  workflows: Workflow[];
  root: string;
  visible: boolean;
  running: boolean;
  run: string;
  folder: string;
  prompt: string;
  /** Saves it. Rejects with the reason if a new part does not fit. */
  onSave(joined: Joined): Promise<void>;
  onRemove(): void;
  onChange(change: { view?: "joined" | "joined-run"; joinedRun?: string; folder?: string; prompt?: string }): void;
  onOpen(workflow: string, run?: string): void;
  notify(message: string): void;
}

/** Workflows drawn as cards, joined where the result of one goes to another. */
export function JoinedView(props: JoinedViewProps) {
  const { joined, running, onSave, onChange } = props;
  const [name, setName] = useState(joined.name);
  return (
    <>
      <header className="bar">
        <input
          className="flow-name"
          aria-label="연결 이름"
          value={name}
          maxLength={60}
          onChange={(event) => setName(event.target.value)}
          onBlur={async () => {
            if (name === joined.name) return;
            try {
              await onSave({ ...joined, name });
            } catch (cause) {
              props.notify(String(cause));
            }
          }}
        />
        <div className="segments" role="group" aria-label="보기">
          <button aria-pressed={!running} onClick={() => onChange({ view: "joined" })}>
            편집
          </button>
          <button aria-pressed={running} onClick={() => onChange({ view: "joined-run" })}>
            실행
          </button>
        </div>
        <MoreMenu title="연결 메뉴">
          <button onClick={props.onRemove}>연결 삭제</button>
        </MoreMenu>
      </header>
      {running ? <Runs {...props} /> : <Editor {...props} />}
    </>
  );
}

function Editor({ joined, workflows, onSave, onOpen }: JoinedViewProps) {
  const [picked, setPicked] = useState("");
  const [refused, setRefused] = useState("");
  const names = new Map(workflows.map((workflow) => [workflow.id, workflow]));
  const cards = joined.items.map((item) => ({ ...item, name: names.get(item.id)?.name ?? "없는 워크플로우" }));
  const selected = cards.find((card) => card.id === picked);
  const left = workflows.filter((workflow) => !joined.items.some((item) => item.id === workflow.id));

  const change = async (items: Joined["items"]) => {
    setRefused("");
    try {
      await onSave({ ...joined, items });
    } catch (cause) {
      setRefused(String(cause));
    }
  };
  const remove = (ids: string[]) => change(removeNodes(joined.items, ids));
  const reason = refused || joined.problem;
  return (
    <>
      <div className="flow-row">
        <select aria-label="워크플로우 추가" value="" disabled={left.length === 0} onChange={(event) => change(addMember(joined.items, event.target.value))}>
          <option value="">{left.length > 0 ? "워크플로우 추가…" : "더 추가할 워크플로우가 없습니다"}</option>
          {left.map((workflow) => (
            <option key={workflow.id} value={workflow.id}>
              {workflow.name}
            </option>
          ))}
        </select>
      </div>
      {reason && (
        <p className="error" role="alert">
          {refused ? "잇지 않았습니다. " : "지금은 실행할 수 없습니다. "}
          {reason}
        </p>
      )}
      <div className="flow-canvas">
        <Graph
          nodes={cards}
          selected={picked}
          who={(card) => `노드 ${names.get(card.id)?.nodes.length ?? 0}개`}
          onSelect={setPicked}
          edit={{
            // The core decides, because it can say why not.
            canConnect: () => true,
            connect: (from, to) => change(connect(joined.items, from, to, true)),
            disconnect: (cut) => change(disconnect(joined.items, cut)),
            move: (moved) => change(joined.items.map((item) => ({ ...item, ...moved.get(item.id) }))),
            remove,
          }}
        />
        {selected && (
          <aside className="flow-form">
            <h3>{selected.name}</h3>
            <p className="muted">
              {selected.after.length > 0
                ? `${selected.after.map((id) => `‘${names.get(id)?.name ?? id}’`).join(", ")}의 결과를 받습니다.`
                : "앞 워크플로우가 없어서 바로 시작합니다."}
            </p>
            <div className="flow-row">
              <button onClick={() => onOpen(selected.id)}>워크플로우 열기</button>
              <button onClick={() => remove([selected.id])}>연결에서 빼기</button>
            </div>
          </aside>
        )}
      </div>
      <p className="flow-hint">아래쪽 점을 다음 워크플로우로 끌면, 앞의 결과가 확정된 뒤에 시작합니다. 바로 저장됩니다.</p>
    </>
  );
}

const when = (at: number) => new Date(at).toLocaleString("ko-KR", { dateStyle: "short", timeStyle: "short" });

function Runs(props: JoinedViewProps) {
  const { joined, run, onChange } = props;
  const [runs, setRuns] = useState<JoinedRun[]>([]);
  const [folder, setFolder] = useState(props.folder || props.root);
  const [prompt, setPrompt] = useState(props.prompt);
  const [error, setError] = useState("");
  const [starting, setStarting] = useState(false);
  const [starts, setStarts] = useState(false);

  useEffect(() => {
    let current = true;
    invoke<JoinedRun[]>("joined_runs", { id: joined.id }).then(
      (found) => {
        if (!current) return;
        setRuns(found);
        if (!run && found.length > 0) onChange({ joinedRun: found[0].id });
      },
      (cause) => current && setError(String(cause)),
    );
    return () => {
      current = false;
    };
  }, [joined.id, run]);

  const start = async (event: FormEvent) => {
    event.preventDefault();
    setStarting(true);
    setError("");
    try {
      const { id } = await invoke<JoinedRun>("joined_start", { id: joined.id, folder: folder.trim(), prompt });
      onChange({ joinedRun: id });
      setStarts(false);
    } catch (cause) {
      setError(String(cause));
    } finally {
      setStarting(false);
    }
  };
  return (
    <div className="flow-run">
      {runs.length > 0 && (
        <div className="flow-row flow-runs">
          <select aria-label="지난 실행" value={run} onChange={(event) => onChange({ joinedRun: event.target.value })}>
            {!runs.some((other) => other.id === run) && <option value={run}>방금 시작한 실행</option>}
            {runs.map((other) => (
              <option key={other.id} value={other.id}>
                {[when(other.created_at), other.prompt.trim().split("\n")[0].slice(0, 60)].filter(Boolean).join(" · ")}
              </option>
            ))}
          </select>
          <button aria-pressed={starts} onClick={() => setStarts(!starts)}>
            새로 실행
          </button>
        </div>
      )}
      {(starts || runs.length === 0) && (
        <form className="flow-start" onSubmit={start}>
          <textarea
            aria-label="전체 요청"
            placeholder="전체 요청 (선택). 모든 워크플로우에 전달됩니다"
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
        </form>
      )}
      {error && <p className="error" role="alert">{error}</p>}
      {run ? <Run key={run} {...props} /> : <p className="flow-empty">아직 실행한 적이 없습니다.</p>}
    </div>
  );
}

function Run({ run: id, visible, workflows, onOpen, notify }: JoinedViewProps) {
  const [run, setRun] = useState<JoinedRun | null>(null);
  const [turn, setTurn] = useState(0);
  const [busy, setBusy] = useState(false);
  const [picked, setPicked] = useState("");
  const [error, setError] = useState("");
  useShown(id, visible);

  // Also after everything has ended: a workflow can be carried on from its own screen.
  usePolling(visible, `${id} ${turn}`, async (isCurrent) => {
    try {
      const next = await invoke<JoinedRun>("joined_run", { id });
      if (!isCurrent()) return;
      setRun(next);
      setError("");
    } catch (cause) {
      if (isCurrent()) setError(String(cause));
    }
  });

  if (!run) return <p className={error ? "flow-empty error" : "flow-empty"}>{error || "불러오는 중입니다…"}</p>;
  const act = async (command: string, args: Record<string, unknown>) => {
    setBusy(true);
    try {
      await invoke(command, { run: id, ...args });
      setTurn((count) => count + 1);
    } catch (cause) {
      notify(String(cause));
    } finally {
      setBusy(false);
    }
  };
  const phases = new Map(run.items.map((item) => [item.id, joinedPhase(item)]));
  const main = ["feedback", "failed", "running"].map((wanted) => run.items.find((item) => phases.get(item.id) === wanted)).find(Boolean) ?? run.items.at(-1);
  const selected = run.items.find((item) => item.id === picked) ?? main;
  const waits = run.items.some((item) => !item.run);
  return (
    <>
      <div className="flow-row flow-status">
        <strong>{joinedStatus(run)}</strong>
        {(waits || run.held) && (
          <button disabled={busy} onClick={() => act("joined_hold", { held: !run.held })} title="도는 워크플로우는 끝까지 두고 다음 것을 시작하지 않습니다">
            {run.held ? "계속" : "다음 시작 멈추기"}
          </button>
        )}
      </div>
      {error && <p className="error" role="alert">{error}</p>}
      <div className="flow-canvas">
        <Graph
          nodes={run.items}
          selected={selected?.id ?? ""}
          who={(card) => `노드 ${workflows.find((workflow) => workflow.id === card.id)?.nodes.length ?? 0}개`}
          phase={(card) => phases.get(card.id) ?? "waiting"}
          onSelect={setPicked}
        />
        {selected && (
          <aside className="flow-form">
            <h3>{selected.name}</h3>
            <StateName state={phases.get(selected.id)!} />
            {selected.error && <p className="error">시작하지 못했습니다. {selected.error.text}</p>}
            <p className="muted">{joinedWaitReason(selected, run)}</p>
            <div className="flow-row">
              {selected.run && <button onClick={() => onOpen(selected.id, selected.run!)}>실행과 결과 보기</button>}
              {selected.error && (
                <button disabled={busy} onClick={() => act("joined_retry", { workflow: selected.id })}>
                  다시 시작
                </button>
              )}
            </div>
          </aside>
        )}
      </div>
    </>
  );
}
