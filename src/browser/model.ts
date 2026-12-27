/** Mirrors `View` in src-tauri/src/browser/mod.rs. No DOM here, for the tests. */
export interface BrowserView {
  on: boolean;
  /** Where the user has signed in for the agents. */
  sites: { host: string; since: number }[];
  /** Where an agent needs a login. */
  asked: { host: string; url: string; reason: string; since: number }[];
  /** Whether each is installed. */
  lightpanda: boolean;
  chrome: boolean;
  /** The Chrome window for signing in. Without a host, it is open for the extension only. */
  window: { state: "closed" } | { state: "open"; host: string | null } | { state: "reading" };
  problem: string | null;
}

/** For one line. Null while the user has nothing to look at. */
export function stateText({ on, sites }: BrowserView): string | null {
  if (!on) return null;
  return sites.length === 0 ? "켜짐" : `켜짐 · 로그인 ${sites.length}곳`;
}
