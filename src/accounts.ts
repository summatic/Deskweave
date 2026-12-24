/** Picks what the status bar shows out of the agents' own answers. No DOM here, for the tests. */

/** Mirrors src-tauri/src/accounts.rs. The answers belong to the agents, so any field can be missing. */
export interface AccountStatus {
  claude: { installed: boolean; auth: ClaudeAuth | null; usage: ClaudeUsage | null; error: string | null };
  codex: {
    installed: boolean;
    account: { account?: CodexAccount | null } | null;
    limits: CodexLimits | null;
    error: string | null;
  };
  warnings: string[];
}

interface ClaudeAuth {
  loggedIn: boolean;
  email?: string | null;
  orgName?: string | null;
  subscriptionType?: string | null;
}

interface ClaudeWindow {
  utilization?: number | null;
  resets_at?: string | null;
}

interface ClaudeUsage {
  rate_limits?: {
    five_hour?: ClaudeWindow | null;
    seven_day?: ClaudeWindow | null;
    model_scoped?: (ClaudeWindow & { display_name: string })[] | null;
    extra_usage?: { is_enabled: boolean; utilization?: number | null } | null;
  } | null;
}

interface CodexAccount {
  type: string;
  email?: string | null;
  planType?: string | null;
  workspaceName?: string | null;
}

interface CodexWindow {
  usedPercent: number;
  windowDurationMins?: number | null;
  resetsAt?: number | null;
}

interface CodexBucket {
  limitId?: string | null;
  limitName?: string | null;
  primary?: CodexWindow | null;
  secondary?: CodexWindow | null;
}

interface CodexLimits {
  rateLimits?: CodexBucket | null;
  rateLimitsByLimitId?: Record<string, CodexBucket> | null;
}

export interface Limit {
  label: string;
  /** 0 to 100 */
  used: number;
  resetsAt?: Date;
  /** Applies to all use and not to one model, so the bar has room for it. */
  main: boolean;
  /** The model that the limit is for, in the agent's words. */
  model?: string;
}

/** The names that the core knows the agents by. */
export type AgentId = "claude" | "codex" | "antigravity";

export interface Agent {
  id: AgentId;
  name: string;
  signedIn: boolean;
  account?: string;
  organization?: string;
  plan?: string;
  limits: Limit[];
  problem?: string;
}

const HIGH_USE = 80;
/** Use beyond the plan, which costs extra. */
const EXTRA = "추가 사용";

export const isHigh = (limit: Limit) => limit.used >= HIGH_USE;

/** Agents that are not installed are left out. */
export function agentsOf({ claude, codex }: AccountStatus): Agent[] {
  const agents = [];
  if (claude.installed) agents.push(claudeAgent(claude));
  if (codex.installed) agents.push(codexAgent(codex));
  return agents;
}

/** What to know before giving work to a model: whether its agent is signed in and what is left of the plan. */
export function readiness(
  status: AccountStatus,
  id: "claude" | "codex",
  model: string,
): { text: string; warn: boolean } {
  const agent = agentsOf(status).find((agent) => agent.id === id);
  if (!agent) return { text: "설치 안 됨", warn: true };
  if (!agent.signedIn) return { text: agent.problem ? "계정 확인 못 함" : "로그인 안 됨", warn: true };
  const limits = agent.limits.filter((limit) => limit.main || isFor(limit, model));
  if (limits.length === 0) return { text: "남은 사용량 모름", warn: false };
  const spent = limits.find((limit) => limit.used >= 100);
  // Paid use goes on when the plan is spent.
  const extra = agent.limits.find((limit) => limit.label === EXTRA && limit.used < 100);
  if (spent && extra) return { text: `${spent.label} 사용량을 다 써서 추가 사용으로 진행`, warn: true };
  if (spent) {
    const reset = spent.resetsAt ? `, ${whenText(spent.resetsAt)}에 초기화` : "";
    return { text: `${spent.label} 사용량을 다 씀${reset}`, warn: true };
  }
  const left = limits.map(({ label, used }) => `${label} ${Math.floor(100 - used)}%`);
  return { text: `${left.join(" · ")} 남음`, warn: limits.some(isHigh) };
}

/** "Opus" is the limit of "opus" and of "claude-opus-5". The default model is not known here. */
const isFor = ({ model: limited }: Limit, model: string) =>
  Boolean(limited) && model.toLowerCase().includes(limited!.toLowerCase());

function claudeAgent({ auth, usage, error }: AccountStatus["claude"]): Agent {
  const signedIn = auth?.loggedIn === true;
  const limits = signedIn ? claudeLimits(usage) : [];
  return {
    id: "claude",
    name: "Claude Code",
    signedIn,
    account: signedIn ? auth.email || "API 키" : undefined,
    organization: auth?.orgName || undefined,
    plan: planName(auth?.subscriptionType),
    limits,
    problem: problemOf(auth !== null, signedIn, limits, error),
  };
}

function codexAgent({ account: answer, limits: usage, error }: AccountStatus["codex"]): Agent {
  const account = answer?.account;
  const limits = account ? codexLimits(usage) : [];
  return {
    id: "codex",
    name: "Codex",
    signedIn: Boolean(account),
    account: account ? account.email || "API 키" : undefined,
    organization: account?.workspaceName || undefined,
    plan: planName(account?.planType),
    limits,
    problem: problemOf(answer !== null, Boolean(account), limits, error),
  };
}

function problemOf(answered: boolean, signedIn: boolean, limits: Limit[], error: string | null) {
  if (!answered) return `계정을 읽지 못했습니다. ${error ?? ""}`.trim();
  if (signedIn && limits.length === 0) return `사용량을 읽지 못했습니다. ${error ?? ""}`.trim();
}

function claudeLimits(usage: ClaudeUsage | null): Limit[] {
  const limits = usage?.rate_limits;
  if (!limits) return [];
  const rows: [string, ClaudeWindow | null | undefined, boolean, string?][] = [
    ["5시간", limits.five_hour, true],
    ["주간", limits.seven_day, true],
    ...(limits.model_scoped ?? []).map(
      (window) => [`주간 ${window.display_name}`, window, false, window.display_name] as [string, ClaudeWindow, boolean, string],
    ),
    [EXTRA, limits.extra_usage?.is_enabled ? limits.extra_usage : null, false],
  ];
  return rows.flatMap(([label, window, main, model]) =>
    typeof window?.utilization === "number"
      ? [{ label, used: window.utilization, resetsAt: dateOf(window.resets_at), main, model }]
      : [],
  );
}

function codexLimits(usage: CodexLimits | null): Limit[] {
  const main = usage?.rateLimits;
  if (!main) return [];
  const others = Object.entries(usage.rateLimitsByLimitId ?? {})
    .filter(([id]) => id !== main.limitId)
    .map(([, bucket]) => bucket);
  return [main, ...others].flatMap((bucket) =>
    [bucket.primary, bucket.secondary].flatMap((window) => {
      if (!window) return [];
      const isMain = bucket === main;
      const length = windowName(window.windowDurationMins);
      return [
        {
          label: isMain ? length : `${length} ${bucket.limitName ?? bucket.limitId ?? ""}`.trim(),
          used: window.usedPercent,
          resetsAt: window.resetsAt ? new Date(window.resetsAt * 1000) : undefined,
          main: isMain,
          model: isMain ? undefined : (bucket.limitName ?? undefined),
        },
      ];
    }),
  );
}

function windowName(minutes: number | null | undefined): string {
  if (!minutes) return "한도";
  if (minutes === 7 * 24 * 60) return "주간";
  if (minutes >= 24 * 60) return `${Math.round(minutes / (24 * 60))}일`;
  return minutes >= 60 ? `${Math.round(minutes / 60)}시간` : `${minutes}분`;
}

function planName(plan: string | null | undefined): string | undefined {
  if (!plan || plan === "unknown") return undefined;
  return plan[0].toUpperCase() + plan.slice(1).replaceAll("_", " ");
}

function dateOf(text: string | null | undefined): Date | undefined {
  const date = new Date(text ?? "");
  return Number.isNaN(date.getTime()) ? undefined : date;
}

/** "오후 3:20" today, "12월 25일 (목) 오후 3:20" on another day. */
export function whenText(date: Date, now = new Date()): string {
  const time = { hour: "numeric", minute: "2-digit" } as const;
  if (date.toDateString() === now.toDateString()) return date.toLocaleTimeString("ko-KR", time);
  return date.toLocaleString("ko-KR", { month: "long", day: "numeric", weekday: "short", ...time });
}
