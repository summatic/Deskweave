import type { ComponentType } from "react";
import { elapsed, type Item } from "../inbox/items.ts";
import type { Task } from "../secretary/model.ts";
import type { Send } from "../slack/model.ts";
import { SendReview } from "./SendReview.tsx";
import { TaskDecision } from "./TaskDecision.tsx";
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
  return (
    <article className="card" data-state="feedback">
      <h3>{task.title}</h3>
      <TaskDecision task={task} onOpen={onOpen} />
    </article>
  );
}
