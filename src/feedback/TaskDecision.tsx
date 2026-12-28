import { useState } from "react";
import { ChangesIcon, DocumentIcon, WorkflowIcon } from "../icons.tsx";
import { Prose } from "../prose.tsx";
import type { FeedbackAction, Task } from "../secretary/model.ts";
import { giveFeedback } from "../secretary/store.ts";
import "./feedback.css";

interface TaskDecisionProps {
  /** It has a result that waits for the user. */
  task: Task;
  onOpen(kind: string, params: object): void;
}

/** What came out of a task and what the user can do with it, for a card that already has the title. */
export function TaskDecision({ task, onOpen }: TaskDecisionProps) {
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
    <>
      <Prose text={conclusion} />
      {feedback && (
        <>
          <div className="feedback-question">
            <Prose text={feedback.question} />
          </div>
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
      {notes > 0 && <p className="feedback-meta">결과와 코드에 단 코멘트 {notes}개는 수정 지시나 답과 함께 전달됩니다.</p>}
      <textarea
        className="feedback-text"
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
    </>
  );
}

/** One line until it is asked for, which says how much was checked and how much was not. */
function Facts({ groups }: { groups: [title: string, lines: string[]][] }) {
  const some = groups.filter(([, lines]) => lines.length > 0);
  if (some.length === 0) return null;
  return (
    <details className="feedback-facts">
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
