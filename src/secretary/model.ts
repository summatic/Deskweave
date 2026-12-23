/** What src-tauri/src/desk.rs answers. Times are Unix milliseconds. */

import type { State } from "../states.ts";
import type { Choice } from "../workflows/model.ts";

export interface Secretary {
  ready: boolean;
  model: string | null;
  /** Why it cannot answer, in words for the user. */
  problem: string | null;
}

export interface Turn {
  id: string;
  from: "user" | "secretary";
  text: string;
  at: number;
  /** A turn of the user waits until the reply is stored. A failed one can be sent again. */
  state: "waiting" | "done" | "failed";
  error: string | null;
  /** Set on the reply that handed work to a lead. */
  task: string | null;
}

export interface TaskResult {
  version: number;
  /** How many comments the user has on parts of it. */
  notes: number;
  status: "done" | "failed" | "needs_feedback";
  conclusion: string;
  /** The path is relative to the window's artifacts folder. */
  artifact: { title: string; path: string };
  verification: { what: string; criterion: string; result: string }[];
  feedback: { question: string; options: { label: string; consequence: string }[]; blocks: string } | null;
  next: string | null;
  limits: string[];
  /** Whether approving puts changes into the original project. */
  changes: boolean;
  /** When they went in. */
  applied: number | null;
}

export interface Task {
  id: string;
  title: string;
  instruction: string;
  /** The original project, as an absolute path. */
  folder: string | null;
  state: State;
  stage: "planning" | "running" | "reporting" | null;
  error: string | null;
  /** The one of the lead's current pass. `workflows` has those of all passes. */
  workflow: string | null;
  workflows: string[];
  run: string | null;
  /** Null while a node of the run asks. That question is answered like any other of a run. */
  result: TaskResult | null;
  /** How many results its passes came to, also while the next one is made. */
  versions: number;
  created: number;
  updated: number;
}

/** An empty model means the agent's own default. */
export interface Assistants {
  secretary: Choice;
  lead: Choice;
}

/**
 * "approve" applies the changes, if any, and closes the task as done, "answer" lets the lead go on with the comment as the decision,
 * "revise" makes it do the work again with the comment, and "reject" stops it.
 */
export type FeedbackAction = "approve" | "answer" | "revise" | "reject";

export interface Chat {
  secretary: Secretary;
  turns: Turn[];
  tasks: Task[];
}

export const STAGE_NAMES = { planning: "계획하는 중", running: "작업하는 중", reporting: "결과 정리하는 중" };

/** Whether the task can be stopped. A finished result is decided on instead. */
export const canCancel = ({ state, result }: Task) =>
  state === "running" || state === "waiting" || (state === "feedback" && !result);

/** Results that wait for the user's decision. */
export const tasksToReview = (tasks: Task[]) => tasks.filter(({ state, result }) => state === "feedback" && result);
