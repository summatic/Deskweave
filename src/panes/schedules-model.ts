/** Shapes of Evoroute's schedules (only the fields shown here) and the text made from them. */
import type { Agent } from "./agents-model.ts";

export type Repeat = "daily" | "weekdays" | "weekly" | "once";

/** What the form edits. */
export interface Draft {
  id: string | null;
  name: string;
  workflow: string;
  agent: Agent;
  folder: string;
  prompt: string;
  repeat: Repeat;
  /** 0 is Sunday. Only for "weekly". */
  days: number[];
  /** "09:00" */
  time: string;
  /** "2026-12-24". Only for "once". */
  date: string;
  enabled: boolean;
}

export type Timing = { cron: string } | { run_at: number };

export interface Definition {
  name?: string;
  workflow: string;
  inputs?: { folder?: string; prompt?: string };
  agents?: string[];
  cron?: string;
  run_at?: number;
  enabled?: boolean;
}

export interface ScheduleRow {
  id: string;
  name: string;
  enabled: boolean;
  cron: string | null;
  run_at: number | null;
  next_run_at: number | null;
  /** Null for a schedule from Evoroute's own config file, which cannot be changed here. */
  definition: Definition | null;
  recent_runs: { status: string; mission_id: string | null; mission_status: string | null; error: string | null; started_at: number }[];
}

export interface WorkflowRow {
  id: string;
  description: string | null;
}

const BUILT_IN: Record<string, string> = {
  "deskweave-ask": "읽고 답하기",
  "deskweave-change": "복제본에서 수정",
};
const DAY_NAMES = ["일", "월", "화", "수", "목", "금", "토"];
/** Monday first. */
export const DAYS = [1, 2, 3, 4, 5, 6, 0].map((day) => ({ day, name: DAY_NAMES[day]! }));

export function isBuiltIn(workflow: string): boolean {
  return workflow in BUILT_IN;
}

export function workflowName(id: string, workflows: WorkflowRow[]): string {
  return BUILT_IN[id] ?? (workflows.find((workflow) => workflow.id === id)?.description || id);
}

const pad = (value: number) => String(value).padStart(2, "0");

function localDate(at: Date): string {
  return `${at.getFullYear()}-${pad(at.getMonth() + 1)}-${pad(at.getDate())}`;
}

export function newDraft(folder: string, now: Date): Draft {
  const tomorrow = new Date(now.getFullYear(), now.getMonth(), now.getDate() + 1);
  return {
    id: null,
    name: "",
    workflow: "deskweave-ask",
    agent: "auto",
    folder,
    prompt: "",
    repeat: "weekdays",
    days: [1],
    time: "09:00",
    date: localDate(tomorrow),
    enabled: true,
  };
}

/** Null when the time cannot be used, such as a weekly schedule without a day. */
export function timingOf({ repeat, days, time, date }: Draft): Timing | null {
  const [hour, minute] = time.split(":").map(Number);
  if (hour === undefined || minute === undefined || Number.isNaN(hour + minute) || time === "") return null;
  if (repeat === "once") {
    const at = new Date(`${date}T${time}`).getTime();
    return Number.isNaN(at) ? null : { run_at: at };
  }
  if (repeat === "weekly" && days.length === 0) return null;
  const weekdays = { daily: "*", weekdays: "1-5", weekly: [...days].sort((a, b) => a - b).join(",") }[repeat];
  return { cron: `${minute} ${hour} * * ${weekdays}` };
}

/** The reverse of `timingOf`. Null for a cron line that the form cannot show. */
function readCron(cron: string): Pick<Draft, "repeat" | "days" | "time"> | null {
  const match = /^(\d{1,2}) (\d{1,2}) \* \* (\*|1-5|[0-6](?:,[0-6])*)$/.exec(cron);
  if (!match) return null;
  const [, minute, hour, days] = match as unknown as [string, string, string, string];
  const time = `${pad(Number(hour))}:${pad(Number(minute))}`;
  if (days === "*") return { repeat: "daily", days: [], time };
  if (days === "1-5") return { repeat: "weekdays", days: [], time };
  return { repeat: "weekly", days: days.split(",").map(Number), time };
}

/** Null when the schedule was made elsewhere in a way that the form cannot show. */
export function draftOf(row: ScheduleRow): Draft | null {
  const { definition } = row;
  if (!definition) return null;
  const at = new Date(row.run_at ?? 0);
  const timing = row.cron === null
    ? row.run_at === null
      ? null
      : { repeat: "once" as const, days: [], time: `${pad(at.getHours())}:${pad(at.getMinutes())}` }
    : readCron(row.cron);
  if (!timing) return null;
  const [agent, ...others] = definition.agents ?? [];
  return {
    id: row.id,
    name: definition.name ?? "",
    workflow: definition.workflow,
    agent: agent && others.length === 0 ? (agent as Agent) : "auto",
    folder: definition.inputs?.folder ?? "",
    prompt: definition.inputs?.prompt ?? "",
    ...timing,
    date: localDate(row.run_at === null ? new Date() : at),
    enabled: row.enabled,
  };
}

/** Evoroute puts the ones that are on first, which would move a row away when it is switched. */
export function inOrder(rows: ScheduleRow[]): ScheduleRow[] {
  return [...rows].sort((a, b) => a.name.localeCompare(b.name) || a.id.localeCompare(b.id));
}

export function describeTime(at: number): string {
  const date = new Date(at);
  return `${date.getMonth() + 1}월 ${date.getDate()}일(${DAY_NAMES[date.getDay()]}) ${pad(date.getHours())}:${pad(date.getMinutes())}`;
}

export function describeTiming(row: Pick<ScheduleRow, "cron" | "run_at">): string {
  if (row.run_at !== null) return "한 번";
  const timing = row.cron === null ? null : readCron(row.cron);
  if (!timing) return row.cron ?? "";
  const days = {
    daily: "매일",
    weekdays: "평일",
    weekly: `매주 ${DAYS.filter(({ day }) => timing.days.includes(day)).map(({ name }) => name).join("·")}`,
    once: "",
  }[timing.repeat];
  return `${days} ${timing.time}`;
}

/** When a workflow starts by itself next, or an empty text if it has no schedule. */
export function describeSchedules(rows: ScheduleRow[], workflow: string): string {
  const own = rows.filter(({ definition }) => definition?.workflow === workflow);
  if (own.length === 0) return "";
  const times = own.flatMap(({ next_run_at }) => next_run_at ?? []);
  return times.length > 0 ? `다음 예약 ${describeTime(Math.min(...times))}` : "앞으로 실행할 예약 없음";
}

export function describeNext(row: ScheduleRow): string {
  if (row.next_run_at !== null) return `다음 실행 ${describeTime(row.next_run_at)}`;
  return row.enabled ? "실행함" : "꺼짐";
}

/** Evoroute puts the schedule's id in front of the title, which says nothing to a reader. */
export function withoutScheduleTag(title: string): string {
  return title.replace(/^\[schedule:\S+ run:\S+\] /, "");
}
