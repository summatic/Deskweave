/** Bots as src-tauri/src/bots.rs keeps them. No DOM here, for the tests. */

import type { Mode } from "../panes/agents-model.ts";
import type { Choice } from "../workflows/model.ts";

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

/** Without the empty lines that are there while the user types. */
export function tidy(bot: Bot): Bot {
  const lines = (list: string[]) => list.map((line) => line.trim()).filter(Boolean);
  const { limits } = bot;
  return { ...bot, limits: { ...limits, commands: lines(limits.commands), files: lines(limits.files) } };
}

/** Whether it has limits that only Claude Code can keep. */
export function needsClaude(bot: Bot): boolean {
  const { limits, hooks } = tidy(bot);
  const { commands, files, no_web, rules, max_turns } = limits;
  return no_web || max_turns !== null || [commands, files, rules, hooks].some((list) => list.length > 0);
}
