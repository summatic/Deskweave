/** What src-tauri/src/desk.rs answers. Times are Unix milliseconds. */

import { whenText } from "../accounts.ts";
import { AGENT_NAMES } from "../panes/agents-model.ts";
import type { Published } from "../publish/model.ts";
import type { Answer, Send } from "../slack/model.ts";
import type { State } from "../states.ts";
import type { Choice } from "../workflows/model.ts";

/** Why nobody can go on now, and when a plan starts over if that is known. */
export interface Hold {
  reason: string;
  until: number | null;
}

export interface Handover {
  from: Choice;
  to: Choice;
  reason: string;
  at: number;
}

export interface Secretary {
  ready: boolean;
  model: string | null;
  /** Why it cannot answer, in words for the user. */
  problem: string | null;
  /** Set while what was said waits because no agent has enough left. */
  hold: Hold | null;
}

/** A file that the user sent along. */
export interface Attached {
  name: string;
  /** The app's own copy. */
  path: string;
}

/** The kinds that the page, Claude Code and Codex all show. */
export const isPicture = (name: string) => /\.(png|jpe?g|gif|webp)$/i.test(name);

/** The ID and the file name of a copy, which are the end of its path. */
export const copyOf = (path: string) => path.split("/").slice(-2);

/** The address src-tauri/src/documents.rs serves a copy at. */
export const pictureUrl = (path: string) => `attached://localhost/${copyOf(path).map(encodeURIComponent).join("/")}`;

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
  /** Who wrote this reply. Null for the user's words and for old replies. */
  by: Choice | null;
  /** Left out if there are none. */
  files?: Attached[];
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
  /** Whether the app has made a commit of them, and whether that is on GitHub. */
  committed: boolean;
  pushed: boolean;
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
  /** Why the lead planned it like this. Empty if it did not say. */
  why: string;
  /** The name of the user's own workflow that the lead chose. */
  saved: string | null;
  /** The nodes that went to another model than the one for their difficulty, and why. */
  moved: string[];
  /** Null while a node of the run asks. That question is answered like any other of a run. */
  result: TaskResult | null;
  /** How many results its passes came to, also while the next one is made. */
  versions: number;
  /** Every change of the lead in the current pass, oldest first. */
  handovers: Handover[];
  hold: Hold | null;
  /** The last commit that the app made of its changes. */
  published: Published | null;
  created: number;
  updated: number;
}

/** An empty model means the agent's own default. */
export interface Assistants {
  secretary: Choice;
  lead: Choice;
  /** Whether another agent stands in for them when they run low. */
  balance: boolean;
  /** Below this many percent left the other one takes over. */
  line: number;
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
  /** What came back to the secretary's messages. */
  answers: Answer[];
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

export function holdText({ reason, until }: Hold): string {
  return until ? `${reason} ${whenText(new Date(until))}에 초기화되면 이어서 합니다.` : reason;
}

/** The model if one was chosen, or else whose default it is. */
export const choiceName = ({ agent, model }: Choice) => model.trim() || AGENT_NAMES[agent];

/** The last change of the lead, with how many there were if it was not the only one. */
export function handoverText(handovers: Handover[]): string {
  const last = handovers.at(-1);
  if (!last) return "";
  const count = handovers.length > 1 ? ` · 모두 ${handovers.length}번 바뀜` : "";
  return `리드가 ${choiceName(last.from)}에서 ${choiceName(last.to)}로 바뀜 (${whenText(new Date(last.at))})${count}`;
}
