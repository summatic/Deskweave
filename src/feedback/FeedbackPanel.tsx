import { type ComponentType, useState } from "react";
import { ChangesIcon, DocumentIcon, WorkflowIcon } from "../icons.tsx";
import { elapsed, type Item } from "../inbox/items.ts";
import type { FeedbackAction, Task } from "../secretary/model.ts";
import { giveFeedback } from "../secretary/store.ts";
import type { Send } from "../slack/model.ts";
import { SendReview } from "./SendReview.tsx";
import "./feedback.css";

/**
 * To let the user answer without leaving the panel, add src/inbox/answers/<kind>.tsx, named after the
 * pane that the item opens. Its default export is a component that gets the item.
 */
const answers = import.meta.glob<ComponentType<{ item: Item }>>("../inbox/answers/*.tsx", {
  eager: true,
  import: "default",
});

interface FeedbackListProps {
  /** Agents that asked something. */
  questions: Item[];
  /** Results of leads that the user has to decide on. */
  tasks: Task[];
  /** Messages to agents outside that the user has to approve, or that did not go out. */
  sends: Send[];
  onOpen(kind: string, params: object): void;
}

/** Everything that stands still until the user decides. */
export function FeedbackList({ questions, tasks, sends, onOpen }: FeedbackListProps) {
  return (
    <div className="feedback">
      {questions.length + tasks.length + sends.length === 0 && (
        <p className="empty">지금은 기다리는 일이 없습니다. 터미널에서 켠 에이전트도 답이 필요하면 여기에 나타납니다.</p>
      )}
      {sends.map((send) => (
        <SendReview key={send.id} send={send} onOpen={onOpen} />
      ))}
      {tasks.map((task) => (
        <TaskReview key={task.id} task={task} onOpen={onOpen} />
      ))}
      {questions.map((item) => (
        <Question key={item.id} item={item} onOpen={() => onOpen(item.open.kind, item.open.params)} />
      ))}
    </div>
  );
}

const OPEN_TEXT: Record<string, string> = { terminal: "터미널에서 답하기", browser: "로그인하러 가기" };

function Question({ item, onOpen }: { item: Item; onOpen(): void }) {
  const Answer = answers[`../inbox/answers/${item.open.kind}.tsx`];
  return (
    <article className="card" data-state="feedback">
      <h3>{item.title || item.agent}</h3>
      <p className="feedback-meta">{[item.agent, elapsed(item.since, Date.now())].filter(Boolean).join(" · ")}</p>
      {Answer ? <Answer item={item} /> : item.detail && <pre>{item.detail}</pre>}
      <button className={Answer ? "quiet" : undefined} onClick={onOpen}>{OPEN_TEXT[item.open.kind] ?? "작업 보기"}</button>
    </article>
  );
}

function TaskReview({ task, onOpen }: { task: Task; onOpen: FeedbackListProps["onOpen"] }) {
  const [comment, setComment] = useState("");
  const [sending, setSending] = useState(false);
  const [error, setError] = useState("");
  const { status, conclusion, artifact, version, notes, verification, feedback, limits, changes } = task.result!;
  const empty = comment.trim() === "";

  const decide = async (action: FeedbackAction, text = comment) => {
    setSending(true);
    setError("");
    try {
      await giveFeedback(task.id, action, text.trim());
      setComment("");
    } catch (cause) {
      setError(`전달하지 못했습니다. ${cause}`);
    } finally {
      setSending(false);
    }
  };
  return (
    <article className="card" data-state="feedback">
      <h3>{task.title}</h3>
      <p>{conclusion}</p>
      {feedback && (
        <>
          <p className="feedback-question">{feedback.question}</p>
          {feedback.options.map(({ label, consequence }) => (
            <button key={label} className="feedback-option" disabled={sending} onClick={() => decide("answer", label)}>
              {label}
              <small>{consequence}</small>
            </button>
          ))}
        </>
      )}
      <div className="feedback-row feedback-links">
        <button className="quiet" onClick={() => onOpen("task-result", { task: task.id })}>
          <DocumentIcon /> {artifact.title}
          {version > 1 && ` v${version}`}
        </button>
        {changes && (
          <button className="quiet" onClick={() => onOpen("task-changes", { task: task.id, title: task.title })}>
            <ChangesIcon /> 바뀐 코드
          </button>
        )}
        {task.workflow && (
          <button className="quiet" onClick={() => onOpen("workflows", { workflow: task.workflow, ...(task.run && { view: "run", run: task.run }) })}>
            <WorkflowIcon /> 워크플로우
          </button>
        )}
      </div>
      <Facts
        groups={[
          ["확인한 것", verification.map(({ what, result }) => `${what}: ${result}`)],
          ["확인하지 못한 것", limits],
        ]}
      />
      {notes > 0 && <p className="feedback-meta">결과에 단 코멘트 {notes}개는 수정 지시나 답과 함께 전달됩니다.</p>}
      <textarea
        aria-label="피드백"
        placeholder={feedback ? "직접 답하거나 고칠 점을 적어 주세요" : "고칠 점을 적으면 다시 시킬 수 있습니다"}
        rows={1}
        value={comment}
        onChange={(event) => setComment(event.target.value)}
      />
      <div className="feedback-row">
        {feedback && !empty && (
          <button className="primary" disabled={sending} onClick={() => decide("answer")}>
            답 보내기
          </button>
        )}
        {status !== "failed" && (
          <button className={feedback ? undefined : "primary"} disabled={sending} onClick={() => decide("approve")}>
            {changes ? "승인하고 원본에 적용" : "승인"}
          </button>
        )}
        {(!empty || notes > 0) && (
          <button disabled={sending} title="적은 내용과 코멘트대로 다시 합니다" onClick={() => decide("revise")}>
            수정 지시
          </button>
        )}
        <button className="quiet muted" disabled={sending} title="여기서 멈춥니다. 다시 실행은 따로 누릅니다" onClick={() => decide("reject")}>
          반려
        </button>
      </div>
      {(error || task.error) && (
        <p className="error" role="alert">
          {error || task.error}
        </p>
      )}
    </article>
  );
}

/** One line until it is asked for, which says how much was checked and how much was not. */
function Facts({ groups }: { groups: [title: string, lines: string[]][] }) {
  const some = groups.filter(([, lines]) => lines.length > 0);
  if (some.length === 0) return null;
  return (
    <details>
      <summary>{some.map(([title, lines]) => `${title} ${lines.length}`).join(" · ")}</summary>
      {some.map(([title, lines]) => (
        <section key={title}>
          <strong>{title}</strong>
          <ul>
            {lines.map((line) => (
              <li key={line}>{line}</li>
            ))}
          </ul>
        </section>
      ))}
    </details>
  );
}
