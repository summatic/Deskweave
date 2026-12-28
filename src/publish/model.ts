/** What src-tauri/src/desk/publish.rs answers. */

import type { TaskResult } from "../secretary/model.ts";

export interface Pull {
  /** As "owner/name". */
  repo: string;
  number: number;
  url: string;
  ended: "merged" | "closed" | null;
}

/** A commit that the app made of a task's changes. */
export interface Published {
  branch: string;
  commit: string;
  at: number;
  /** Whether it is on GitHub too. */
  pushed: boolean;
  pull: Pull | null;
}

export interface Place {
  /** The repository on GitHub that the project names, as "owner/name". */
  repo: string | null;
  branch: string | null;
  /** Whether that is a branch that others work from too. */
  shared: boolean;
  base: string | null;
  /** How many commits the branch has that `base` does not. */
  ahead: number;
  suggested: string;
  connected: boolean;
}

export interface Check {
  name: string;
  state: "running" | "done" | "failed";
  url: string | null;
}

export interface PullState {
  ended: Pull["ended"];
  checks: Check[];
}

const list = (title: string, lines: string[]) => lines.length > 0 && `## ${title}\n${lines.map((line) => `- ${line}`).join("\n")}`;

/** The first words of a pull request, from the lead's report. */
export function describe({ conclusion, verification, limits }: Pick<TaskResult, "conclusion" | "verification" | "limits">): string {
  const checked = verification.map(({ what, result }) => `${what}: ${result}`);
  return [conclusion, list("확인한 것", checked), list("확인하지 못한 것", limits)].filter(Boolean).join("\n\n");
}

/** One line on the checks, the worst first. */
export function checksText(checks: Check[]): string {
  if (checks.length === 0) return "아직 검사가 없습니다";
  const count = (state: Check["state"]) => checks.filter((check) => check.state === state).length;
  const [failed, running, done] = [count("failed"), count("running"), count("done")];
  return [failed && `실패 ${failed}`, running && `검사 중 ${running}`, done && `통과 ${done}`].filter(Boolean).join(" · ");
}

/** Fills in GitHub's form for a token that can push, open pull requests and read their checks. */
export function publishTokenUrl(name: string): string {
  const query = new URLSearchParams({
    name,
    expires_in: "90",
    contents: "write",
    pull_requests: "write",
    actions: "read",
    statuses: "read",
  });
  return `https://github.com/settings/personal-access-tokens/new?${query}`;
}
