import { invoke } from "@tauri-apps/api/core";
import { useEffect, useState } from "react";
import { useBots } from "../bots/store.ts";
import { PlusIcon } from "../icons.tsx";
import { definePane, type PaneProps } from "../pane.ts";
import { usePolling } from "../polling.ts";
import { MoreMenu, Popover } from "../popover.tsx";
import { PANES } from "../registry.ts";
import { Graph } from "../workflows/Graph.tsx";
import { JoinedView } from "../workflows/JoinedView.tsx";
import { LevelsForm } from "../workflows/LevelsForm.tsx";
import { Proposals } from "../workflows/Proposals.tsx";
import {
  addNode,
  connect,
  describeWorker,
  disconnect,
  fillLevels,
  type FlowNode,
  type Joined,
  type Levels,
  needsReview,
  newId,
  NO_LEVELS,
  type Question,
  removeNodes,
  TEMPLATES,
  type Workflow,
} from "../workflows/model.ts";
import { NodeEditor } from "../workflows/NodeEditor.tsx";
import { RunView } from "../workflows/RunView.tsx";
import { LEVELS_CHANGED, WORKFLOW_RENAMED } from "../work/listing.ts";
import { AGENT_NAMES, type EngineStatus } from "./agents-model.ts";
import { describeSchedules, type ScheduleRow } from "./schedules-model.ts";
import "../workflows/workflows.css";

interface Params {
  workflow: string;
  /** Changes that are not saved yet. */
  draft: Workflow | null;
  view: "edit" | "run" | "levels" | "joined" | "joined-run";
  run: string;
  joined: string;
  joinedRun: string;
  folder: string;
  prompt: string;
}

/** Schedules change seldom, and mostly in their own pane. */
const SCHEDULES_MS = 10_000;

function WorkflowsPane({ space, visible, params, setParams, setTitle, open, notify }: PaneProps<Params>) {
  const [saved, setSaved] = useState<Workflow[] | null>(null);
  const [joins, setJoins] = useState<Joined[]>([]);
  const [levels, setLevels] = useState<Levels>(NO_LEVELS);
  const [questions, setQuestions] = useState<Question[]>([]);
  const [engine, setEngine] = useState("Evoroute에 연결하고 있습니다…");
  const [draft, setDraft] = useState<Workflow | null>(params.draft ?? null);
  const [node, setNode] = useState("");
  const [removing, setRemoving] = useState(false);
  const bots = useBots().bots ?? [];
  const [asked, setAsked] = useState(0);
  const [schedules, setSchedules] = useState<ScheduleRow[]>([]);

  const load = async () => {
    try {
      const library = await invoke<{ workflows: Workflow[]; levels: Levels }>("workflow_library");
      setSaved(library.workflows);
      setLevels(library.levels);
      setJoins(await invoke<Joined[]>("joined_library"));
    } catch (cause) {
      notify(String(cause));
    }
  };
  const start = async () => {
    try {
      const status = await invoke<EngineStatus>("evoroute_start");
      setEngine(
        status.state === "running"
          ? ""
          : status.state === "outdated"
            ? `Evoroute ${status.version}는 워크플로우를 실행하지 못하는 이전 버전입니다. 업데이트한 뒤 Evoroute를 다시 시작해 주세요.`
            : `${status.address}에서 Evoroute가 응답하지 않습니다.`,
      );
    } catch (cause) {
      setEngine(String(cause));
    }
  };
  useEffect(() => {
    void load();
    void start();
  }, []);

  // Renamed in the work list. A draft would bring the old name back when it is saved.
  useEffect(() => {
    const onRenamed = (event: Event) => {
      const { id, name } = (event as CustomEvent<Workflow>).detail;
      void load();
      if (draft?.id === id) change({ ...draft, name });
    };
    window.addEventListener(WORKFLOW_RENAMED, onRenamed);
    return () => window.removeEventListener(WORKFLOW_RENAMED, onRenamed);
  });

  // Changed in the settings.
  useEffect(() => {
    window.addEventListener(LEVELS_CHANGED, load);
    return () => window.removeEventListener(LEVELS_CHANGED, load);
  }, []);

  usePolling(visible && engine === "", String(asked), async (isCurrent) => {
    try {
      const { interactions } = await invoke<{ interactions: Question[] }>("workflow_questions");
      if (isCurrent()) setQuestions(interactions);
    } catch (cause) {
      if (isCurrent()) setEngine(String(cause));
    }
  });

  usePolling(
    visible && engine === "",
    "",
    async (isCurrent) => {
      // Says nothing when it fails: the questions above report an Evoroute that is gone.
      const answer = await invoke<{ schedules: ScheduleRow[] }>("schedules").catch(() => null);
      if (isCurrent() && answer) setSchedules(answer.schedules);
    },
    SCHEDULES_MS,
  );

  const view = params.view ?? "edit";
  const showsJoined = view === "joined" || view === "joined-run";
  const joined = showsJoined ? joins.find((other) => other.id === params.joined) : undefined;
  const flow = draft ?? saved?.find((other) => other.id === params.workflow) ?? null;
  const title = (showsJoined ? joined : flow)?.name || "워크플로우";
  useEffect(() => setTitle(title), [setTitle, title]);
  const picked = flow?.nodes.find((other) => other.id === node);
  const who = (node: FlowNode) => describeWorker(node, levels, bots, AGENT_NAMES);

  const saveLevels = async (next: Levels) => {
    await invoke("workflow_levels", { levels: next });
    await load();
  };

  /** Typed text goes into the saved layout when the field is left, and the rest at once. */
  const change = (next: Workflow, keep = true) => {
    setDraft(next);
    if (keep) setParams({ draft: next });
  };
  const changeNodes = (nodes: FlowNode[], keep = true) => flow && change({ ...flow, nodes }, keep);

  const save = async (): Promise<boolean> => {
    if (!flow || !draft) return true;
    const problem = await invoke<string | null>("workflow_save", { workflow: flow });
    await load();
    setDraft(null);
    setParams({ draft: null });
    notify(problem ? `저장했지만 아직 실행할 수 없습니다. ${problem}` : "");
    return problem === null;
  };
  const guarded = async (action: () => Promise<unknown>) => {
    try {
      await action();
    } catch (cause) {
      notify(String(cause));
    }
  };
  const show = (id: string) =>
    guarded(async () => {
      if (draft && draft.id !== id) await save();
      setNode("");
      setRemoving(false);
      setParams({ workflow: id, run: "", view: view === "run" ? "run" : "edit" });
    });
  const saveJoined = async (next: Joined) => {
    // Shown at once, so that a moved card does not jump back while it is being saved.
    setJoins((old) => old.map((other) => (other.id === next.id ? { ...next, problem: other.problem } : other)));
    try {
      await invoke("joined_save", { joined: next });
    } finally {
      setJoins(await invoke<Joined[]>("joined_library"));
    }
  };
  const createJoined = () =>
    guarded(async () => {
      await save();
      const next: Joined = { id: newId(), name: "새 연결", items: [] };
      await saveJoined(next);
      setParams({ view: "joined", joined: next.id, joinedRun: "" });
    });
  const removeJoined = () =>
    guarded(async () => {
      await invoke("joined_delete", { id: params.joined });
      setJoins((old) => old.filter((other) => other.id !== params.joined));
      setParams({ view: "edit", joined: "", joinedRun: "" });
    });
  const create = (make: () => Workflow) =>
    guarded(async () => {
      await save();
      const next = make();
      setNode(next.nodes[0]?.id ?? "");
      setDraft(next);
      setParams({ workflow: next.id, draft: next, run: "", view: "edit" });
    });
  const remove = () =>
    guarded(async () => {
      if (!flow) return;
      setRemoving(false);
      if (saved?.some((other) => other.id === flow.id)) await invoke("workflow_delete", { id: flow.id });
      setDraft(null);
      setParams({ workflow: "", draft: null, run: "" });
      await load();
    });

  const schedule = () =>
    guarded(async () => {
      if (!flow) return;
      // Also without changes, because only this tells whether it can run.
      const problem = await invoke<string | null>("workflow_save", { workflow: flow });
      await load();
      setDraft(null);
      setParams({ draft: null });
      if (problem) notify(`아직 예약할 수 없습니다. ${problem}`);
      else open("schedules", { workflow: `dw-${flow.id}`, folder: params.folder ?? "", prompt: params.prompt ?? "" });
    });

  const elsewhere = questions.filter((question) => view !== "run" || question.run !== params.run);
  const openQuestion = () =>
    guarded(async () => {
      const { workflow, run } = elsewhere[0];
      if (draft) await save();
      setParams({ workflow, view: "run", run });
    });

  if (!saved) return <p className="flow-empty">불러오는 중입니다…</p>;
  const scheduled = flow ? describeSchedules(schedules, `dw-${flow.id}`) : "";
  const listed = draft && !saved.some((other) => other.id === draft.id) ? [...saved, draft] : saved;

  return (
    <div className="flow">
      <nav className="flow-side" aria-label="워크플로우">
        <Popover label="새로 만들기" framed>
          {(close) =>
            TEMPLATES.map((template) => (
              <button
                key={template.name}
                onClick={() => {
                  close();
                  void create(template.make);
                }}
              >
                {template.name}
                <span className="muted">{template.about}</span>
              </button>
            ))
          }
        </Popover>
        <ul>
          {listed.map((other) => (
            <li key={other.id}>
              <button className="quiet row" aria-pressed={view !== "levels" && !showsJoined && other.id === flow?.id} onClick={() => show(other.id)}>
                {other.id === draft?.id ? `${draft.name} •` : other.name}
              </button>
            </li>
          ))}
        </ul>
        <div className="flow-group">
          <span>연결</span>
          <button className="quiet" aria-label="새 연결" onClick={createJoined} title="새 연결: 워크플로우끼리 이어서 차례로 실행합니다">
            <PlusIcon />
          </button>
        </div>
        {joins.length > 0 && (
          <ul aria-label="연결한 워크플로우">
            {joins.map((other) => (
              <li key={other.id}>
                <button
                  className="quiet row"
                  aria-pressed={showsJoined && other.id === params.joined}
                  onClick={() =>
                    guarded(async () => {
                      await save();
                      setParams({ view: view === "joined-run" ? view : "joined", joined: other.id, joinedRun: "" });
                    })
                  }
                >
                  {other.name}
                </button>
              </li>
            ))}
          </ul>
        )}
        <button className="quiet row" aria-pressed={view === "levels"} onClick={() => setParams({ view: view === "levels" ? "edit" : "levels" })}>
          난이도별 모델
        </button>
      </nav>
      <div className="flow-main">
        {engine && (
          <div className="flow-row note flow-engine" role="status">
            <span>{engine}</span>
            <button onClick={start}>다시 연결</button>
          </div>
        )}
        {elsewhere.length > 0 && (
          <div className="flow-row note flow-engine" role="status">
            <span>내 답을 기다리는 질문이 {elsewhere.length}개 있습니다.</span>
            <button onClick={openQuestion}>답하러 가기</button>
          </div>
        )}
        {view === "levels" ? (
          <div className="flow-page">
            <Proposals onTaken={load} />
            <LevelsForm
              key={JSON.stringify(levels)}
              space={space.id}
              levels={levels}
              onSave={(next) =>
                guarded(async () => {
                  await saveLevels(next);
                  setParams({ view: "edit" });
                })
              }
            />
          </div>
        ) : showsJoined ? (
          joined ? (
            <JoinedView
              key={joined.id}
              joined={joined}
              workflows={saved}
              root={space.root}
              visible={visible && engine === ""}
              running={view === "joined-run"}
              run={params.joinedRun ?? ""}
              folder={params.folder ?? ""}
              prompt={params.prompt ?? ""}
              onSave={saveJoined}
              onRemove={removeJoined}
              onChange={setParams}
              onOpen={(workflow, run) => {
                setNode("");
                setParams({ workflow, run: run ?? "", view: run ? "run" : "edit" });
              }}
              notify={notify}
            />
          ) : (
            <p className="flow-empty">왼쪽에서 연결을 고르거나 새로 만들어 주세요.</p>
          )
        ) : !flow ? (
          <p className="flow-empty">왼쪽에서 워크플로우를 고르거나 새로 만들어 주세요.</p>
        ) : (
          <>
            <header className="bar">
              <input
                className="flow-name"
                aria-label="워크플로우 이름"
                value={flow.name}
                maxLength={60}
                onChange={(event) => change({ ...flow, name: event.target.value }, false)}
                onBlur={() => draft && setParams({ draft })}
              />
              <div className="segments" role="group" aria-label="보기">
                <button aria-pressed={view === "edit"} onClick={() => setParams({ view: "edit" })}>
                  편집
                </button>
                <button aria-pressed={view === "run"} onClick={() => setParams({ view: "run" })}>
                  실행
                </button>
              </div>
              {scheduled && (
                <button className="quiet muted" onClick={() => open("schedules")} title="예약 실행 창 열기">
                  {scheduled}
                </button>
              )}
              {view !== "run" && (
                <>
                  <button
                    onClick={() => {
                      const next = addNode(flow.nodes, picked);
                      changeNodes([...flow.nodes, next]);
                      setNode(next.id);
                    }}
                  >
                    노드 추가
                  </button>
                  <button className={draft ? "primary" : undefined} disabled={!draft} onClick={() => guarded(save)}>
                    {draft ? "저장" : "저장됨"}
                  </button>
                </>
              )}
              <MoreMenu title="워크플로우 메뉴">
                <button disabled={engine !== ""} onClick={schedule} title="정한 시각에 이 워크플로우를 시작합니다">
                  예약 추가
                </button>
                <button onClick={() => setRemoving(true)}>워크플로우 삭제</button>
              </MoreMenu>
            </header>
            {removing && (
              <div className="flow-row note flow-engine" role="alertdialog" aria-label="워크플로우 삭제">
                <span>이 워크플로우를 삭제할까요? 되돌릴 수 없습니다.</span>
                <button onClick={remove}>워크플로우 삭제</button>
                <button autoFocus onClick={() => setRemoving(false)}>
                  취소
                </button>
              </div>
            )}
            {view === "run" ? (
              <RunView
                key={flow.id}
                workflow={flow}
                root={space.root}
                visible={visible && engine === ""}
                run={params.run ?? ""}
                folder={params.folder ?? ""}
                prompt={params.prompt ?? ""}
                questions={questions}
                who={who}
                onChange={setParams}
                onBeforeRun={save}
                onAnswered={() => setAsked((count) => count + 1)}
                onShowChanges={
                  PANES.has("changes")
                    ? (folder, node) =>
                        open("changes", { folder, node: node?.id, nodeName: node?.name, since: undefined, file: undefined })
                    : undefined
                }
                notify={notify}
              />
            ) : (
              <div className="flow-canvas">
                <Graph
                  key={flow.id}
                  nodes={flow.nodes}
                  reviewed={(other) => needsReview(other, bots)}
                  selected={node}
                  who={who}
                  onSelect={setNode}
                  edit={{
                    move: (moved) => changeNodes(flow.nodes.map((other) => ({ ...other, ...moved.get(other.id) }))),
                    connect: (from, to) => changeNodes(connect(flow.nodes, from, to)),
                    disconnect: (cut) => changeNodes(disconnect(flow.nodes, cut)),
                    remove: (ids) => changeNodes(removeNodes(flow.nodes, ids)),
                  }}
                />
                {picked && (
                  <aside onBlur={() => draft && setParams({ draft })}>
                    <NodeEditor
                      key={picked.id}
                      space={space.id}
                      node={picked}
                      nodes={flow.nodes}
                      levels={levels}
                      bots={bots}
                      onChange={(part) =>
                        changeNodes(flow.nodes.map((other) => (other === picked ? { ...other, ...part } : other)), false)
                      }
                      onOpenLevels={() => setParams({ view: "levels" })}
                      onFillLevels={() => guarded(() => saveLevels(fillLevels(levels)))}
                      onRemove={() => changeNodes(removeNodes(flow.nodes, [picked.id]))}
                    />
                  </aside>
                )}
              </div>
            )}
            {view !== "run" && <p className="flow-hint">노드를 누르면 할 일과 모델을 정합니다. 아래쪽 점을 다음 노드로 끌면 결과가 이어집니다.</p>}
          </>
        )}
      </div>
    </div>
  );
}

/** The host is what the narrow layout measures. */
function WorkflowsHost(props: PaneProps<Params>) {
  return (
    <div className="flow-host">
      <WorkflowsPane {...props} />
    </div>
  );
}

export default definePane<Params>({ title: "워크플로우", key: "workflow", component: WorkflowsHost });
