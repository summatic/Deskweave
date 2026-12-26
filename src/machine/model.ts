/** Mirrors `View` in src-tauri/src/machine/mod.rs. No DOM here, for the tests. */
export interface Machine {
  host: string;
  /** Whether delegated work runs there. */
  work: boolean;
  ports: number[];
}

export interface MachineView {
  machine: Machine | null;
  state: "off" | "connecting" | "connected" | "lost";
  problem: string | null;
  warnings: string[];
  /** Whether Herdr is there, which its terminals need. */
  herdr: boolean;
  /** Names in the user's SSH settings. */
  hosts: string[];
}

export const STATE_TEXT: Record<MachineView["state"], string> = {
  off: "연결 안 됨",
  connecting: "연결하는 중…",
  connected: "연결됨",
  lost: "끊김 · 저절로 다시 연결합니다",
};

/** For the narrow menu. Its own page tells the rest. */
export function menuText(view: MachineView | null): string {
  if (!view?.machine) return "연결 안 됨";
  return view.state === "lost" ? "끊김" : view.state === "connected" ? view.machine.host : "연결하는 중…";
}

/** Null if it is not one that can be opened. The core checks it again. */
export function portOf(text: string): number | null {
  const port = /^\d{4,5}$/.test(text.trim()) ? Number(text) : 0;
  return port >= 1024 && port <= 65535 ? port : null;
}

/** The name of a terminal on another machine begins with that machine. */
export const hostOf = (terminal: string): string | null => (terminal.includes("/") ? terminal.split("/")[0] : null);

/** Stands for a terminal there that is still to be made. */
export const newTerminalOn = (host: string): string => `${host}/`;
