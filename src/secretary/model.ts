/** What src-tauri/src/desk.rs answers. Times are Unix milliseconds. */

import type { Send } from "../slack/model.ts";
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
  /** The side chat that it was said in. Null for the main conversation. */
  side: string | null;
  /** The side chat that the user took this over from. */
  adopted: string | null;
}

/** A chat beside the main conversation, which knows the main one up to when it began. */
export interface Side {
  id: string;
  title: string;
  at: number;
  closed: boolean;
}

/** The user began something new after the turn `after`. */
export interface Topic {
  after: string;
  at: number;
}

export type NoteKind = "decision" | "exclusion" | "open" | "promise" | "style";

/** Something said that must not get lost. `quote` stands in the turn word for word. */
export interface Note {
  id: string;
  kind: NoteKind;
  text: string;
  quote: string;
  turn: string;
}

/** What the secretary would get of a conversation now. */
export interface Memory {
  digest: {
    /** The summary. Empty when a topic ended there. */
    gist: string;
    notes: Note[];
    closed: { note: Note; turn: string | null; reason: string }[];
    at: number;
  } | null;
  summarised: number;
  verbatim: number;
  verbatim_from: string | null;
  left_out: number;
  problem: string | null;
}

export interface TaskResult {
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
  /** To agents outside, by the secretary and by the user. */
  sends: Send[];
  sides: Side[];
  topics: Topic[];
}

export const NOTE_KINDS: [NoteKind, string][] = [
  ["decision", "결정"],
  ["exclusion", "하지 않기로 한 것"],
  ["open", "아직 정하지 않은 것"],
  ["promise", "나중에 하기로 한 것"],
  ["style", "말투와 호칭"],
];

export const turnsOf = (turns: Turn[], side: string | null) => turns.filter((turn) => turn.side === side);

/** Whether something was said since the last topic, and nothing waits for its answer. */
export function canBeginTopic({ turns, topics }: Pick<Chat, "turns" | "topics">): boolean {
  const main = turnsOf(turns, null);
  const last = main.at(-1);
  return last !== undefined && last.id !== topics.at(-1)?.after && main.every(({ state }) => state !== "waiting");
}

export const STAGE_NAMES = { planning: "계획하는 중", running: "작업하는 중", reporting: "결과 정리하는 중" };

/** Whether the task can be stopped. A finished result is decided on instead. */
export const canCancel = ({ state, result }: Task) =>
  state === "running" || state === "waiting" || (state === "feedback" && !result);

/** Results that wait for the user's decision. */
export const tasksToReview = (tasks: Task[]) => tasks.filter(({ state, result }) => state === "feedback" && result);
