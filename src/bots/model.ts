/** Bots as src-tauri/src/bots.rs keeps them. No DOM here, for the tests. */

import { elapsed } from "../inbox/items.ts";
import { AGENT_NAMES, duration, type Mode } from "../panes/agents-model.ts";
import type { Choice } from "../workflows/model.ts";

/** The core refuses a longer name. */
export const MOST_NAME = 40;

export type Moment = "before_tool" | "after_tool" | "stop";

export interface Hook {
  on: Moment;
  /** Names of tools as a pattern. Empty for every tool. */
  tools: string;
  run: string;
}

export interface Bot {
  id: string;
  name: string;
  /** What the secretary and the lead choose it by. */
  description: string;
  instructions: string;
  /** Null for the model of the work's difficulty. */
  choice: Choice | null;
  mode: Mode;
  review: boolean;
  limits: { commands: string[]; files: string[]; no_web: boolean; rules: string[]; max_turns: number | null };
  hooks: Hook[];
  max_minutes: number | null;
  /** The secretary and the lead give it no new work. The core leaves it out if not. */
  paused?: boolean;
  /** Fields of the bot's file that the app does not follow. */
  ignored: string[];
}

export const MOMENTS: Record<Moment, string> = {
  before_tool: "도구를 쓰기 전",
  after_tool: "도구를 쓴 뒤",
  stop: "일을 끝낼 때",
};

export const newBot = (id: string): Bot => ({
  id,
  name: "",
  description: "",
  instructions: "",
  choice: null,
  mode: "ask",
  review: false,
  limits: { commands: [], files: [], no_web: false, rules: [], max_turns: null },
  hooks: [],
  max_minutes: null,
  ignored: [],
});

/** What the records say about a bot, as src-tauri/src/history.rs counts it. */
export interface BotRecord {
  bot: string;
  done: number;
  failed: number;
  average_ms: number | null;
  /** When it last ended something, in Unix milliseconds. */
  last: number | null;
}

export function describeRecord(record: BotRecord | undefined, now: number): string {
  if (!record) return "아직 끝낸 일이 없습니다";
  const { done, failed, average_ms, last } = record;
  const ago = elapsed(last, now);
  return [
    `완료 ${done}번`,
    failed > 0 && `실패 ${failed}번`,
    average_ms !== null && `평균 ${duration(0, average_ms, now)}`,
    ago && (ago === "방금" ? "방금 끝남" : `${ago} 전에 끝남`),
  ]
    .filter(Boolean)
    .join(" · ");
}

/** A bot to begin a new one from. Fields that the app does not follow stay in the first one's file. */
export function copyOf(bot: Bot, id: string, names: string[]): Bot {
  let name = "";
  for (let count = 1; !name || names.includes(name); count += 1) {
    const end = count > 1 ? ` 복사본 ${count}` : " 복사본";
    name = [...bot.name].slice(0, MOST_NAME - end.length).join("") + end;
  }
  return { ...bot, id, name, paused: false, ignored: [] };
}

/** Without the empty lines that are there while the user types. */
export function tidy(bot: Bot): Bot {
  const lines = (list: string[]) => list.map((line) => line.trim()).filter(Boolean);
  const { limits } = bot;
  return { ...bot, limits: { ...limits, commands: lines(limits.commands), files: lines(limits.files) } };
}

/** Its model in a word or two. */
export const modelOf = ({ choice }: Bot): string => (choice ? choice.model || AGENT_NAMES[choice.agent] : "난이도별");

/** Whether it has limits that only Claude Code can keep. */
export function needsClaude(bot: Bot): boolean {
  const { limits, hooks } = tidy(bot);
  const { commands, files, no_web, rules, max_turns } = limits;
  return no_web || max_turns !== null || [commands, files, rules, hooks].some((list) => list.length > 0);
}
