/** What src-tauri/src/review.rs answers. Times are Unix milliseconds. */

import type { Lines } from "../changes/diff.ts";
import type { FeedbackAction, Task, TaskResult } from "../secretary/model.ts";

export interface Note {
  id: string;
  /** Lines of the version's text, from 0 and without the last one. */
  start: number;
  end: number;
  passage: string;
  /** Set for a comment on changed code. `passage` holds its lines as in a patch then. */
  code?: Place;
  text: string;
  at: number;
}

/** What the user writes. The core adds the rest. */
export type NewNote = Pick<Note, "text" | "passage"> & (Pick<Note, "start" | "end"> | { code: Place });

export interface Place extends Lines {
  path: string;
}

/** Where in the code a comment is, as in "src/a.ts 3–5줄". */
export const placeText = ({ path, from, to }: Place) => `${path} ${from === to ? from : `${from}–${to}`}줄`;

export interface Version {
  number: number;
  title: string;
  /** Markdown. */
  text: string;
  /** Relative to the window's artifacts folder. */
  path: string;
  status: TaskResult["status"];
  conclusion: string;
  notes: Note[];
  remark: { action: FeedbackAction | "retry"; comment: string; at: number } | null;
  /** What became of the comments on the version before, by their place in it, from 1. */
  addressed: { number: number; done: boolean; how: string }[];
  /** Whether the user can still comment on it. */
  open: boolean;
}

export const ACTION_NAMES: Record<NonNullable<Version["remark"]>["action"], string> = {
  approve: "승인",
  answer: "답",
  revise: "수정 지시",
  reject: "반려",
  retry: "다시 실행",
};

/** How src-tauri/src/desk.rs names the file of a version. */
const SHORT_ID = 7;
const FILE = / (t[0-9a-f]{6}) v\d+(?: \(\d+\))?\.md$/;

/** The task whose result this file is a version of. */
export function taskOfFile(tasks: Task[], path: string): Task | undefined {
  const short = FILE.exec(path)?.[1];
  return short === undefined ? undefined : tasks.find(({ id }) => id.slice(0, SHORT_ID) === short);
}

/** Leaves out the files of earlier versions. They are opened from the latest one. */
export function latestResults<File extends { path: string; modified_ms: number }>(files: File[], tasks: Task[]): File[] {
  const latest = new Map<Task, File>();
  const ofTask = files.map((file) => taskOfFile(tasks, file.path));
  files.forEach((file, index) => {
    const task = ofTask[index];
    if (task && file.modified_ms >= (latest.get(task)?.modified_ms ?? 0)) latest.set(task, file);
  });
  return files.filter((file, index) => !ofTask[index] || latest.get(ofTask[index]) === file);
}
