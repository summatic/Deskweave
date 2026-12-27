/** What an agent did, read from its log and from Evoroute's rows, and the text made from it. */

import type { Attempt } from "../panes/agents-model.ts";
import type { State } from "../states.ts";

/** One call of a tool. The times are Unix milliseconds, and null for agents that do not log them. */
export interface Call {
  kind: "call";
  id: string;
  name: string;
  /** What it was called with, on one line. */
  target: string;
  state: State;
  input: string;
  output: string;
  started: number | null;
  finished: number | null;
  /** What a subagent did, if this call started one. Codex does not log it. */
  steps: Activity[] | null;
}

export type Activity = Call | { kind: "said" | "raw"; text: string };

interface Part {
  type: string;
  id?: string;
  text?: string;
  name?: string;
  input?: Record<string, unknown>;
  tool_use_id?: string;
  content?: unknown;
  is_error?: boolean;
}

interface Item {
  id?: string;
  type: string;
  text?: string;
  command?: string;
  aggregated_output?: string;
  exit_code?: number | null;
  status?: string;
  changes?: { path: string }[];
  server?: string;
  tool?: string;
  arguments?: unknown;
  result?: unknown;
  error?: { message?: string } | null;
  query?: string;
  receiver_thread_ids?: string[];
  prompt?: string | null;
  agents_states?: Record<string, { status: string; message: string | null }>;
}

interface LogEvent {
  type?: string;
  subtype?: string;
  timestamp?: string;
  /** The call that started the subagent which this comes from. */
  parent_tool_use_id?: string | null;
  tool_use_result?: { status?: string } | string | null;
  /** On the news of a subagent, which call started it. */
  tool_use_id?: string;
  status?: string;
  summary?: string;
  usage?: { duration_ms?: number };
  message?: { content?: Part[] | string };
  item?: Item;
}

/** Node prints this when Evoroute opens its database. */
const NODE_WARNING = /ExperimentalWarning: SQLite|--trace-warnings/;
/** Events that say nothing to a reader. */
const SILENT = /^(system|user|result|rate_limit_event|stream_event|active_goal|autocompact_state|thread\.|turn\.|item\.)/;
/** A page with several outputs of this size is still quick. */
const MOST_OUTPUT = 10_000;

/**
 * The agents write one JSON event per line. Lines of an unknown shape are kept as they are. Once the
 * agent has `ended`, a call without a result does not run any more.
 */
export function readLog(log: string, ended: boolean): Activity[] {
  const all: Activity[] = [];
  const calls = new Map<string, Call>();
  /** Codex's subagents by their threads. */
  const threads = new Map<string, Call>();
  const add = (call: Omit<Call, "kind" | "steps">, into: Activity[], isAgent = false) => {
    const known = calls.get(call.id);
    if (known) return Object.assign(known, call);
    const added: Call = { kind: "call", ...call, steps: isAgent ? [] : null };
    calls.set(call.id, added);
    into.push(added);
    return added;
  };
  /** Where the steps of a subagent go. The line that started it may be cut off. */
  const stepsOf = (id: string): Activity[] => {
    const call = calls.get(id) ?? add({ id, name: toolName("Agent"), target: "", input: "", output: "", state: "running", started: null, finished: null }, all, true);
    return (call.steps ??= []);
  };
  const keep = (line: string) => {
    const last = all.at(-1);
    if (last?.kind === "raw") last.text += `\n${line}`;
    else all.push({ kind: "raw", text: line });
  };

  for (const line of log.split(/\r?\n/)) {
    if (!line.startsWith("{")) {
      if (line.trim() !== "" && !NODE_WARNING.test(line)) keep(line);
      continue;
    }
    let event: LogEvent;
    try {
      event = JSON.parse(line);
    } catch {
      // The first line is often cut off, because only the end of the log is read.
      continue;
    }
    const { type = "", message, item } = event;
    const at = event.timestamp ? Date.parse(event.timestamp) || null : null;
    if ((type === "assistant" || type === "user") && Array.isArray(message?.content)) {
      const into = event.parent_tool_use_id ? stepsOf(event.parent_tool_use_id) : all;
      for (const part of message.content) {
        if (type === "assistant" && part.type === "text" && part.text) into.push({ kind: "said", text: part.text });
        if (part.type === "tool_use") {
          const isAgent = part.name === "Agent" || part.name === "Task";
          add({ id: part.id ?? `${all.length}`, ...called(part.name ?? "", part.input ?? {}), state: "running", output: "", started: at, finished: null }, into, isAgent);
        }
        const call = part.type === "tool_result" && calls.get(part.tool_use_id ?? "");
        // A subagent in the background only tells that it has begun.
        const began = typeof event.tool_use_result === "object" && event.tool_use_result?.status?.endsWith("_launched");
        if (call && !(call.steps && began)) Object.assign(call, { state: part.is_error ? "failed" : "done", output: shorten(plain(part.content)), finished: at });
      }
    } else if (type === "system" && event.subtype === "task_notification") {
      const call = calls.get(event.tool_use_id ?? "");
      if (!call?.steps || call.state !== "running") continue;
      const took = event.usage?.duration_ms;
      Object.assign(call, {
        state: event.status === "completed" ? "done" : "failed",
        output: shorten(event.summary ?? ""),
        finished: call.started !== null && took !== undefined ? call.started + took : at,
      });
    } else if ((type === "item.started" || type === "item.updated" || type === "item.completed") && item) {
      if (item.type === "agent_message") {
        if (type === "item.completed" && item.text) all.push({ kind: "said", text: item.text });
        continue;
      }
      if (item.type === "collab_tool_call") {
        if (item.tool === "spawn_agent") {
          const id = item.id ?? `${all.length}`;
          const state = item.status === "failed" ? "failed" : "running";
          const prompt = item.prompt ?? "";
          const agent = add({ id, name: toolName("Agent"), target: oneLine(prompt), input: shorten(prompt), output: "", state, started: null, finished: null }, all, true);
          for (const thread of item.receiver_thread_ids ?? []) threads.set(thread, agent);
        }
        // Every one of these calls tells how the subagents it is about are doing.
        for (const [thread, { status, message }] of Object.entries(item.agents_states ?? {})) {
          const agent = threads.get(thread);
          const state = AGENT_STATES[status];
          if (agent && state) Object.assign(agent, { state, output: shorten(message ?? agent.output) });
        }
        continue;
      }
      const call = codexCall(item);
      if (call) add({ id: item.id ?? `${all.length}`, ...call, state: codexState(type, item), started: null, finished: null }, all);
    } else if (!SILENT.test(type)) {
      keep(line);
    }
  }
  if (ended) {
    for (const call of calls.values()) {
      if (call.state === "running") Object.assign(call, { state: "failed", output: call.output || "결과를 받기 전에 끝났습니다." });
    }
  }
  return all;
}

/** Codex's states of a subagent. One that was only closed keeps the state it had. */
const AGENT_STATES: Record<string, State> = {
  pending_init: "running",
  running: "running",
  completed: "done",
  interrupted: "failed",
  errored: "failed",
  not_found: "failed",
};

/** Claude Code's names, in the words of the screens. Others are shown as they are. */
function toolName(name: string): string {
  switch (name) {
    case "Bash":
      return "명령 실행";
    case "Read":
      return "파일 읽기";
    case "Edit":
    case "MultiEdit":
    case "NotebookEdit":
      return "파일 수정";
    case "Write":
      return "파일 쓰기";
    case "Grep":
    case "Glob":
      return "찾기";
    case "WebFetch":
    case "WebSearch":
      return "웹";
    case "Agent":
    case "Task":
      return "하위 에이전트";
    default:
      return name.replace(/^mcp__/, "").replace("__", " · ");
  }
}

function called(name: string, input: Record<string, unknown>): Pick<Call, "name" | "target" | "input"> {
  if (name === "Agent" || name === "Task") {
    // The default kind says nothing.
    const kind = typeof input.subagent_type === "string" && input.subagent_type !== "general-purpose" ? ` · ${input.subagent_type}` : "";
    return { name: toolName(name) + kind, target: oneLine(String(input.description ?? "")), input: shorten(String(input.prompt ?? "")) };
  }
  const target = [input.command, input.file_path, input.notebook_path, input.pattern, input.url, input.query, input.description].find((value) => typeof value === "string");
  // A command says it all. What Claude Code adds to it is only a description.
  const only = typeof input.command === "string" || (target !== undefined && Object.keys(input).length === 1);
  return {
    name: toolName(name),
    target: oneLine(String(target ?? "")),
    input: shorten(only ? String(target) : Object.keys(input).length > 0 ? JSON.stringify(input, null, 2) : ""),
  };
}

function codexCall(item: Item): Pick<Call, "name" | "target" | "input" | "output"> | null {
  switch (item.type) {
    case "command_execution":
      return { name: "명령 실행", target: oneLine(item.command ?? ""), input: shorten(item.command ?? ""), output: shorten(item.aggregated_output ?? "") };
    case "file_change": {
      const paths = item.changes?.map(({ path }) => path) ?? [];
      return { name: "파일 수정", target: paths.join(", "), input: paths.join("\n"), output: "" };
    }
    case "mcp_tool_call":
      return {
        name: [item.server, item.tool].filter(Boolean).join(" · "),
        target: "",
        input: shorten(plain(item.arguments)),
        output: shorten(item.error?.message ?? plain(item.result)),
      };
    case "web_search":
      return { name: "웹", target: oneLine(item.query ?? ""), input: item.query ?? "", output: "" };
    default:
      return null;
  }
}

function codexState(type: string, { status, exit_code, error }: Item): State {
  if (status === "failed" || status === "declined" || error || (exit_code ?? 0) !== 0) return "failed";
  return type === "item.completed" ? "done" : "running";
}

const oneLine = (text: string) => text.trim().replace(/\s+/g, " ");

/** The text of an answer, which may come in parts. */
function plain(content: unknown): string {
  if (content === null || content === undefined) return "";
  if (typeof content === "string") return content;
  if (Array.isArray(content)) return content.map((part) => part?.text ?? `[${part?.type ?? "?"}]`).join("\n");
  return JSON.stringify(content, null, 2);
}

/** Keeps both ends, because what went wrong often stands last. */
function shorten(text: string): string {
  if (text.length <= MOST_OUTPUT) return text;
  return `${text.slice(0, MOST_OUTPUT / 2)}\n⋯\n${text.slice(-MOST_OUTPUT / 2)}`;
}

/** Counts what the subagents did too. */
export function countCalls(all: Activity[]): string {
  const flat = (some: Activity[]): Call[] => some.flatMap((one) => (one.kind === "call" ? [one, ...flat(one.steps ?? [])] : []));
  const calls = flat(all);
  const agents = calls.filter(({ steps }) => steps).length;
  const failed = calls.filter(({ state }) => state === "failed").length;
  return [
    agents > 0 && `하위 에이전트 ${agents}개`,
    calls.length > agents && `도구 ${calls.length - agents}번`,
    failed > 0 && `실패 ${failed}번`,
  ]
    .filter(Boolean)
    .join(" · ");
}

/** Tokens of one attempt. `cached` was read again from the provider's store, which costs far less. */
export interface Tokens {
  input: number;
  output: number;
  cached: number;
}

type Numbers = Record<string, unknown>;

/** What the agents count, each under its own names. */
export interface ProviderUsage {
  usage?: Numbers;
  modelUsage?: Record<string, Numbers>;
}

const number = (value: unknown) => (typeof value === "number" ? value : 0);

/** Reads what the agent's provider said at the end. Null if it said nothing that is understood. */
export function readTokens(said: ProviderUsage | null | undefined): Tokens | null {
  // Claude Code counts its subagents only here.
  const models = Object.values(said?.modelUsage ?? {});
  if (models.length > 0) {
    const sum = (key: string) => models.reduce((total, model) => total + number(model[key]), 0);
    return { input: sum("inputTokens") + sum("cacheCreationInputTokens"), output: sum("outputTokens"), cached: sum("cacheReadInputTokens") };
  }
  const usage = said?.usage;
  if (typeof usage?.input_tokens !== "number" || typeof usage.output_tokens !== "number") return null;
  // Codex counts what was cached as input too.
  const within = number(usage.cached_input_tokens);
  return {
    input: usage.input_tokens - within + number(usage.cache_creation_input_tokens),
    output: usage.output_tokens,
    cached: within + number(usage.cache_read_input_tokens),
  };
}

export function addTokens(all: (Tokens | null | undefined)[]): Tokens | null {
  const known = all.filter((tokens) => !!tokens);
  if (known.length === 0) return null;
  const sum = (key: keyof Tokens) => known.reduce((total, tokens) => total + tokens[key], 0);
  return { input: sum("input"), output: sum("output"), cached: sum("cached") };
}

const compact = new Intl.NumberFormat("ko-KR", { notation: "compact", maximumFractionDigits: 1 });

export const tokensText = ({ input, output }: Tokens) => `${compact.format(input + output)} 토큰`;
export const tokensDetail = ({ input, output, cached }: Tokens) =>
  `입력 ${compact.format(input)}, 출력 ${compact.format(output)}. 다시 쓴 캐시(${compact.format(cached)})는 빼고 셉니다.`;

export interface Bar {
  attempt: string;
  state: State;
  /** Shares of the whole, from 0 to 1. */
  start: number;
  width: number;
}

export interface Timeline {
  rows: { id: string; bars: Bar[]; busy: number }[];
  /** How long at least one node worked, and how long none did in between. */
  busy: number;
  idle: number;
}

export const attemptState = ({ finished_at, fail_class }: Pick<Attempt, "finished_at" | "fail_class">): State =>
  finished_at === null ? "running" : fail_class ? "failed" : "done";

type Timed = Pick<Attempt, "id" | "started_at" | "finished_at" | "fail_class">;

/** Puts the attempts of all nodes on one axis. Time in which none worked is cut out, or a night's wait would hide the rest. */
export function timeline(nodes: { id: string; attempts: Timed[] }[], now: number): Timeline {
  const span = (attempt: Timed) => ({ from: attempt.started_at!, to: Math.max(attempt.started_at!, attempt.finished_at ?? now) });
  const begun = ({ started_at }: Timed) => started_at !== null;
  const spans = nodes.flatMap(({ attempts }) => attempts.filter(begun).map(span)).sort((a, b) => a.from - b.from);
  const parts: { from: number; to: number; before: number }[] = [];
  for (const { from, to } of spans) {
    const last = parts.at(-1);
    if (last && from <= last.to) last.to = Math.max(last.to, to);
    else parts.push({ from, to, before: last ? last.before + last.to - last.from : 0 });
  }
  const end = parts.at(-1);
  const busy = end ? end.before + end.to - end.from : 0;
  const place = (time: number) => {
    const part = parts.filter(({ from }) => from <= time).at(-1)!;
    return part.before + time - part.from;
  };
  return {
    busy,
    idle: end ? end.to - parts[0].from - busy : 0,
    rows: nodes.map(({ id, attempts }) => {
      const own = attempts.filter(begun);
      return {
        id,
        busy: own.map(span).reduce((total, { from, to }) => total + to - from, 0),
        bars: own.map((attempt) => {
          const { from, to } = span(attempt);
          return { attempt: attempt.id, state: attemptState(attempt), start: busy && place(from) / busy, width: busy && (to - from) / busy };
        }),
      };
    }),
  };
}

/** How far a run is, for one line. */
export function progressText(nodes: { name: string; state: State }[]): string {
  const done = nodes.filter(({ state }) => state === "done").length;
  const names = (wanted: State) =>
    nodes
      .filter(({ state }) => state === wanted)
      .map(({ name }) => name)
      .join(", ");
  const parts = [`노드 ${nodes.length}개 중 ${done}개 완료`];
  if (names("running")) parts.push(`지금: ${names("running")}`);
  if (names("feedback")) parts.push(`피드백 대기: ${names("feedback")}`);
  if (names("failed")) parts.push(`실패: ${names("failed")}`);
  return parts.join(" · ");
}
