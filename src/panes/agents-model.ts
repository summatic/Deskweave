/** Shapes of Evoroute's answers (only the fields shown here) and the text made from them. */

import type { State } from "../states.ts";

export type Mode = "ask" | "change";
export type Agent = "auto" | "claude" | "codex" | "agy";

export type EngineStatus =
  | { state: "running"; address: string; version: string }
  | { state: "stopped"; address: string; managed: boolean }
  | { state: "outdated"; version: string };

export interface Mission {
  id: string;
  title: string | null;
  workflow_id: string;
  status: string;
  end_reason: string | null;
  created_at: number;
  started_at: number | null;
  finished_at: number | null;
  cancel_requested_at: number | null;
  /** Set while the user has paused it. Its running nodes still finish. */
  held_at?: number | null;
}

export interface MissionSummary extends Mission {
  agents: string[];
}

export interface Attempt {
  id: string;
  agent: string;
  model: string | null;
  model_resolved: string | null;
  status: string;
  fail_class: string | null;
  started_at: number | null;
  finished_at: number | null;
}

export interface MissionDetail {
  mission: Mission & { inputs: Record<string, string> };
  steps: { step_id: string; workspace: string | null; attempts: Attempt[] }[];
}

export interface AgentHealth {
  agent: string;
  model: string;
  state: string;
}

export interface AttemptDetail {
  final_output: { text: string | null; truncated: boolean } | null;
}

export const AGENT_NAMES: Record<string, string> = {
  claude: "Claude Code",
  codex: "Codex",
  agy: "Antigravity",
};

const STATUS_NAMES: Record<string, string> = {
  queued: "대기",
  running: "실행",
  waiting_quota: "대기 · 사용량 회복",
  waiting_input: "피드백 대기",
  waiting_review: "피드백 대기",
  held: "대기 · 이어서 실행",
  paused: "대기 · 일시정지",
  succeeded: "완료",
  failed: "실패",
  canceled: "실패 · 취소함",
  aborted_limit: "실패 · 제한 도달",
  rejected: "실패 · 반려함",
};

const MISSION_STATES: Record<string, State> = {
  queued: "waiting",
  waiting_quota: "waiting",
  waiting_input: "feedback",
  waiting_review: "feedback",
  held: "waiting",
  paused: "waiting",
  succeeded: "done",
  failed: "failed",
  canceled: "failed",
  aborted_limit: "failed",
  rejected: "failed",
};

/** Anything else that Evoroute may answer is a step on the way. */
export const missionState = (status: string): State => MISSION_STATES[status] ?? "running";

const FAILURE_NAMES: Record<string, string> = {
  blocked: "로그인이 필요합니다",
  agent_error: "에이전트가 오류로 끝났습니다",
  exit_nonzero: "에이전트가 오류로 끝났습니다",
  verify: "결과를 확인하지 못했습니다",
  config_tampered: "Evoroute 설정을 바꿔 중단했습니다",
  limited: "사용량 한도에 도달했습니다",
  permission: "권한이 거부됐습니다",
  timeout: "시간이 초과됐습니다",
  stalled: "오래 응답이 없어 멈췄습니다",
  launch: "실행하지 못했습니다",
  lost: "실행 기록을 잃었습니다",
  canceled: "취소됐습니다",
};

export function missionStatus(mission: Mission): string {
  if (mission.finished_at === null && mission.cancel_requested_at !== null) return "실행 · 취소하는 중";
  return statusName(mission.status);
}

export function statusName(status: string): string {
  return STATUS_NAMES[status] ?? status;
}

export function engineMessage(engine: EngineStatus | null): string {
  if (engine === null) return "Evoroute에 연결하고 있습니다…";
  if (engine.state === "outdated") return `Evoroute ${engine.version || "(버전 모름)"}는 너무 오래된 버전입니다. 업데이트한 뒤 다시 연결해 주세요.`;
  if (engine.state === "stopped") return `${engine.address}에서 Evoroute가 응답하지 않습니다. SSH 연결과 Evoroute 실행 상태를 확인해 주세요.`;
  return "";
}

export function failureName(failClass: string): string {
  return FAILURE_NAMES[failClass] ?? failClass;
}

export function duration(from: number | null, to: number | null, now: number): string {
  if (from === null) return "";
  const seconds = Math.max(0, Math.round(((to ?? now) - from) / 1000));
  if (seconds < 60) return `${seconds}초`;
  const minutes = Math.floor(seconds / 60);
  return minutes < 60 ? `${minutes}분 ${seconds % 60}초` : `${Math.floor(minutes / 60)}시간 ${minutes % 60}분`;
}

/** Node prints this when Evoroute opens its database. */
const NODE_WARNING = /ExperimentalWarning: SQLite|--trace-warnings/;

/** The agents write one JSON event per line. Lines of an unknown shape are kept as they are. */
export function describeLog(text: string): string {
  return text
    .split(/\r?\n/)
    .flatMap((line) => {
      if (!line.startsWith("{")) return line.trim() === "" || NODE_WARNING.test(line) ? [] : [line];
      let event: LogEvent;
      try {
        event = JSON.parse(line);
      } catch {
        // The first line is often cut off, because only the end of the log is read.
        return [];
      }
      return describeEvent(event) ?? [line];
    })
    .join("\n");
}

interface LogEvent {
  type?: string;
  message?: { content?: { type: string; text?: string; name?: string; input?: Record<string, unknown> }[] | string };
  item?: { type: string; text?: string; command?: string; changes?: { path: string }[] };
}

/** Returns no lines for events that say nothing to a reader, and null for an unknown shape. */
function describeEvent({ type, message, item }: LogEvent): string[] | null {
  if (type === "assistant" && Array.isArray(message?.content)) {
    return message.content.flatMap((part) => {
      if (part.type === "text" && part.text) return [part.text];
      if (part.type !== "tool_use") return [];
      const target = part.input?.command ?? part.input?.file_path ?? part.input?.pattern ?? "";
      return [`▸ ${part.name} ${String(target)}`.trimEnd()];
    });
  }
  if (type === "item.completed" && item) {
    if (item.type === "agent_message" && item.text) return [item.text];
    if (item.type === "command_execution") return [`▸ ${item.command}`];
    if (item.type === "file_change") return [`▸ 수정: ${item.changes?.map((change) => change.path).join(", ")}`];
    return [];
  }
  if (type && /^(system|user|result|rate_limit_event|stream_event|thread\.|turn\.|item\.)/.test(type)) return [];
  return null;
}

/** The folder that a job changes, from its first attempt on. */
export function changedClone({ mission, steps }: MissionDetail): string | null {
  return mission.workflow_id === "deskweave-change" ? (steps[0]?.workspace ?? null) : null;
}

/** Run in the original repository, this brings in the branch that the job committed to and shows it. */
export function fetchCommand(detail: MissionDetail): string | null {
  const clone = changedClone(detail);
  if (detail.mission.status !== "succeeded" || !clone) return null;
  return fetchFrom(clone, detail.mission.id);
}

export function fetchFrom(clone: string, mission: string): string {
  return `git fetch '${clone.replaceAll("'", `'\\''`)}' evo/${mission} && git diff HEAD...FETCH_HEAD`;
}
