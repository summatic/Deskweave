import { invoke } from "@tauri-apps/api/core";
import { type FormEvent, useEffect, useRef, useState } from "react";
import { definePane, type PaneProps } from "../pane.ts";
import { useShown } from "../inbox/store.ts";
import { usePolling } from "../polling.ts";
import { type Agent, type EngineStatus, engineMessage, statusName } from "./agents-model.ts";
import {
  DAYS,
  describeNext,
  describeTime,
  describeTiming,
  type Draft,
  draftOf,
  inOrder,
  isBuiltIn,
  newDraft,
  type Repeat,
  type ScheduleRow,
  timingOf,
  workflowName,
  type WorkflowRow,
} from "./schedules-model.ts";
import "./schedules.css";

interface Answer {
  schedules: ScheduleRow[];
  workflows: WorkflowRow[];
}

function save(draft: Draft, workflows: WorkflowRow[]): Promise<Answer> {
  const timing = timingOf(draft);
  if (!timing) return Promise.reject("실행할 요일과 시각을 골라 주세요.");
  if (draft.enabled && "run_at" in timing && timing.run_at <= Date.now()) return Promise.reject("이미 지난 시각입니다.");
  const { id, workflow, agent, folder, prompt, enabled } = draft;
  const name = draft.name.trim() || (prompt.trim().split("\n")[0] ?? "").slice(0, 80);
  return invoke<Answer>("save_schedule", {
    schedule: { id, name: name || workflowName(workflow, workflows), workflow, agent, folder: folder.trim(), prompt, timing, enabled },
  });
}

interface Params {
  /** Opens the form for a new schedule of this workflow, once. */
  workflow: string;
  folder: string;
  prompt: string;
}

function SchedulesPane({ space, visible, params, setParams, open, notify }: PaneProps<Params>) {
  const [engine, setEngine] = useState<EngineStatus | null>(null);
  const [answer, setAnswer] = useState<Answer | null>(null);
  const [draft, setDraft] = useState<Draft | null>(null);
  const [error, setError] = useState("");
  // An answer that was asked for before a change must not undo the change on the screen.
  const changes = useRef(0);
  const running = engine?.state === "running";
  // The list says for each schedule why its last turn could not start.
  useShown("schedules", visible && running && !error && answer !== null && draft === null);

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
  useEffect(() => {
    const { workflow, folder, prompt } = params;
    if (!workflow) return;
    setDraft({ ...newDraft(folder || space.root, new Date()), workflow, prompt: prompt ?? "" });
    setParams({ workflow: "", folder: "", prompt: "" });
    // The list may be older than the workflow.
    setAnswer(null);
    changes.current += 1;
  }, [params.workflow]);

  usePolling(running && visible, String(answer === null), async (isCurrent) => {
    const before = changes.current;
    try {
      const next = await invoke<Answer>("schedules");
      if (!isCurrent()) return;
      if (before === changes.current) setAnswer(next);
      setError("");
    } catch (cause) {
      if (isCurrent()) setError(String(cause));
    }
  });

  /** Returns the reason when the change was refused. */
  const change = async (request: () => Promise<Answer>): Promise<string> => {
    changes.current += 1;
    try {
      const next = await request();
      changes.current += 1;
      setAnswer(next);
      return "";
    } catch (cause) {
      return String(cause);
    }
  };

  if (!running || error || !answer) {
    return (
      <div className="schedules-offline">
        <p className={error ? "error" : undefined} role="status">{error || engineMessage(engine) || "불러오는 중입니다…"}</p>
        {(error || (engine && !running)) && <button onClick={connect}>다시 연결</button>}
      </div>
    );
  }
  if (draft) {
    return (
      <div className="page">
        <ScheduleForm
          space={space}
          workflows={answer.workflows}
          draft={draft}
          setDraft={setDraft}
          onCancel={() => setDraft(null)}
          onSave={async () => {
            const reason = await change(() => save(draft, answer.workflows));
            if (!reason) setDraft(null);
            return reason;
          }}
        />
      </div>
    );
  }
  const { schedules, workflows } = answer;
  return (
    <div className="page">
      <header className="bar">
        <h2 className="bar-title">예약 {schedules.length > 0 && <span className="muted">{schedules.length}</span>}</h2>
        <button className="primary" onClick={() => setDraft(newDraft(space.root, new Date()))}>
          예약 추가
        </button>
      </header>
      <div className="page-body">
        {schedules.length === 0 && <p className="muted">정한 시각에 워크플로우를 시작합니다. 아직 예약이 없습니다.</p>}
        <ul className="lines" aria-label="예약">
          {inOrder(schedules).map((row) => (
            <ScheduleItem
              key={row.id}
              row={row}
              workflows={workflows}
              onEdit={setDraft}
              onChange={async (request) => notify(await change(request))}
              onShow={(selected) => open("agents", { selected })}
            />
          ))}
        </ul>
        <p className="muted schedules-note">
          앱을 닫아도 실행됩니다. Mac이 꺼져 있거나 잠자는 동안 지난 예약은 Mac을 깨우거나 앱을 다시 열었을 때 한 번 실행합니다.
        </p>
      </div>
    </div>
  );
}

interface ItemProps {
  row: ScheduleRow;
  workflows: WorkflowRow[];
  onEdit(draft: Draft): void;
  onChange(request: () => Promise<Answer>): Promise<void>;
  onShow(mission: string): void;
}

function ScheduleItem({ row, workflows, onEdit, onChange, onShow }: ItemProps) {
  const [confirming, setConfirming] = useState(false);
  const [busy, setBusy] = useState(false);
  const draft = draftOf(row);
  const last = row.recent_runs[0];
  const done = row.run_at !== null && row.enabled && row.next_run_at === null;

  const request = async (send: () => Promise<Answer>) => {
    setBusy(true);
    await onChange(send);
    setBusy(false);
  };

  return (
    <li>
      {draft && !done && (
        <input
          type="checkbox"
          aria-label={`${row.name} 켜기`}
          title={row.enabled ? "켜짐" : "꺼짐"}
          checked={row.enabled}
          disabled={busy}
          onChange={() => request(() => save({ ...draft, enabled: !row.enabled }, workflows))}
        />
      )}
      <div className="line-text">
        <strong>{row.name}</strong>
        <div>
          {describeTiming(row)} <span className="muted">· {describeNext(row)}</span>
        </div>
        <small>
          {row.definition ? workflowName(row.definition.workflow, workflows) : "Evoroute 설정 파일에 있는 예약이라 여기서 바꿀 수 없습니다."}
          {last && (
            <span className={last.error ? "error" : undefined}>
              {" · "}지난 실행 {describeTime(last.started_at)}{" "}
              {last.error ? `시작하지 못함: ${last.error}` : last.mission_status && statusName(last.mission_status)}
            </span>
          )}
        </small>
      </div>
      {confirming ? (
        <>
          <span>이 예약을 지울까요?</span>
          <button disabled={busy} onClick={() => request(() => invoke<Answer>("delete_schedule", { id: row.id }))}>
            예약 지우기
          </button>
          <button autoFocus onClick={() => setConfirming(false)}>
            취소
          </button>
        </>
      ) : (
        <>
          {last?.mission_id && <button onClick={() => onShow(last.mission_id!)}>결과 보기</button>}
          {draft && <button onClick={() => onEdit(draft)}>수정</button>}
          {row.definition && (
            <button className="quiet muted" onClick={() => setConfirming(true)}>
              삭제
            </button>
          )}
        </>
      )}
    </li>
  );
}

interface FormProps {
  space: PaneProps["space"];
  workflows: WorkflowRow[];
  draft: Draft;
  setDraft(draft: Draft): void;
  onCancel(): void;
  onSave(): Promise<string>;
}

function ScheduleForm({ space, workflows, draft, setDraft, onCancel, onSave }: FormProps) {
  const [error, setError] = useState("");
  const [saving, setSaving] = useState(false);
  const set = (change: Partial<Draft>) => setDraft({ ...draft, ...change });
  const personal = space.id === "personal";
  const codexAllowed = personal && draft.workflow === "deskweave-change";

  const submit = async (event: FormEvent) => {
    event.preventDefault();
    setSaving(true);
    const reason = await onSave();
    if (!reason) return;
    setError(reason);
    setSaving(false);
  };

  return (
    <form className="page" onSubmit={submit}>
      <header className="bar">
        <h2 className="bar-title">{draft.id ? "예약 수정" : "새 예약"}</h2>
        <button type="button" onClick={onCancel}>
          취소
        </button>
        <button disabled={saving}>저장</button>
      </header>
      <div className="page-body schedules-form">
        {error && <p className="error" role="alert">{error}</p>}
        <label>
          워크플로우
          <select value={draft.workflow} onChange={(event) => set({ workflow: event.target.value, agent: "auto" })}>
            {workflows.map(({ id }) => (
              <option key={id} value={id}>
                {workflowName(id, workflows)}
              </option>
            ))}
          </select>
        </label>
        <label>
          맡길 일
          <textarea rows={4} value={draft.prompt} required={isBuiltIn(draft.workflow)} onChange={(event) => set({ prompt: event.target.value })} />
        </label>
        <label>
          작업할 폴더
          <input value={draft.folder} spellCheck={false} required onChange={(event) => set({ folder: event.target.value })} />
        </label>
        {isBuiltIn(draft.workflow) && (
          <label>
            에이전트
            <select value={draft.agent} onChange={(event) => set({ agent: event.target.value as Agent })}>
              <option value="auto">자동 선택</option>
              <option value="claude">Claude Code</option>
              {codexAllowed && <option value="codex">Codex</option>}
              {personal && <option value="agy">Antigravity</option>}
            </select>
          </label>
        )}
        <div className="schedules-row">
          <label>
            반복
            <select value={draft.repeat} onChange={(event) => set({ repeat: event.target.value as Repeat })}>
              <option value="daily">매일</option>
              <option value="weekdays">평일</option>
              <option value="weekly">요일 고르기</option>
              <option value="once">한 번만</option>
            </select>
          </label>
          {draft.repeat === "once" && (
            <label>
              날짜
              <input type="date" value={draft.date} required onChange={(event) => set({ date: event.target.value })} />
            </label>
          )}
          <label>
            시각
            <input type="time" value={draft.time} required onChange={(event) => set({ time: event.target.value })} />
          </label>
        </div>
        {draft.repeat === "weekly" && (
          <fieldset className="schedules-row">
            <legend>요일</legend>
            {DAYS.map(({ day, name }) => (
              <label key={day} className="schedules-check">
                <input
                  type="checkbox"
                  checked={draft.days.includes(day)}
                  onChange={({ target }) => set({ days: target.checked ? [...draft.days, day] : draft.days.filter((other) => other !== day) })}
                />
                {name}
              </label>
            ))}
          </fieldset>
        )}
        <label>
          이름
          <input value={draft.name} maxLength={80} placeholder="비워 두면 맡길 일의 첫 줄을 씁니다" onChange={(event) => set({ name: event.target.value })} />
        </label>
      </div>
    </form>
  );
}

export default definePane<Params>({ title: "예약 실행", component: SchedulesPane });
