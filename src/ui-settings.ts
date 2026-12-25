import { useSyncExternalStore } from "react";

/** What only the page acts on. Both windows share it, like the theme. The core keeps the rest, see preferences.rs. */
export interface UiSettings {
  terminalSize: number;
  /** Empty for the app's own. */
  terminalFont: string;
  lineHeight: number;
  cursorStyle: "block" | "bar" | "underline";
  cursorBlink: boolean;
  copyOnSelect: boolean;
  /** Of the conversation and the documents. */
  readingSize: number;
  /** Otherwise Enter begins a new line, and only ⌘Enter sends. */
  enterSends: boolean;
  hangulFix: boolean;
}

export const DEFAULTS: UiSettings = {
  terminalSize: 13,
  terminalFont: "",
  lineHeight: 1,
  cursorStyle: "block",
  cursorBlink: false,
  copyOnSelect: false,
  readingSize: 14,
  enterSends: true,
  hangulFix: true,
};

export const TERMINAL_SIZES = [10, 11, 12, 13, 14, 15, 16, 18, 20, 24];
export const READING_SIZES = [12, 13, 14, 15, 16, 18, 20];
export const LINE_HEIGHTS = [1, 1.1, 1.2, 1.4];
export const CURSOR_STYLES = { block: "블록", bar: "세로줄", underline: "밑줄" };

const KEY = "ui";
const OWN_FONTS = 'Menlo, "Apple SD Gothic Neo", "Noto Sans Mono CJK KR", monospace';
const listeners = new Set<() => void>();
let settings = DEFAULTS;

/** Leaves out what this version does not know, or could not show. */
export function readSettings(saved: string | null): UiSettings {
  let known: Record<string, unknown> = {};
  try {
    known = Object(JSON.parse(saved ?? "{}"));
  } catch {
    // Broken text counts as nothing saved.
  }
  const allowed: { [Name in keyof UiSettings]?: readonly unknown[] } = {
    terminalSize: TERMINAL_SIZES,
    lineHeight: LINE_HEIGHTS,
    cursorStyle: Object.keys(CURSOR_STYLES),
    readingSize: READING_SIZES,
  };
  const names = Object.keys(DEFAULTS) as (keyof UiSettings)[];
  const usable = names.filter((name) => {
    const value = known[name];
    return allowed[name]?.includes(value) ?? typeof value === typeof DEFAULTS[name];
  });
  return { ...DEFAULTS, ...Object.fromEntries(usable.map((name) => [name, known[name]])) };
}

function apply(): void {
  settings = readSettings(localStorage.getItem(KEY));
  document.documentElement.style.setProperty("--reading-size", `${settings.readingSize}px`);
  listeners.forEach((listener) => listener());
}

export function startUiSettings(): void {
  apply();
  // The other window changed it.
  window.addEventListener("storage", apply);
}

export const uiSettings = () => settings;

export function changeUi(change: Partial<UiSettings>): void {
  localStorage.setItem(KEY, JSON.stringify({ ...settings, ...change }));
  apply();
}

export function onUiChange(listener: () => void): () => void {
  listeners.add(listener);
  return () => listeners.delete(listener);
}

export const useUiSettings = () => useSyncExternalStore(onUiChange, uiSettings);

/** In the shape that xterm takes. A font that the Mac does not have falls back to the app's own. */
export function terminalOptions({ terminalFont, terminalSize, lineHeight, cursorStyle, cursorBlink }: UiSettings) {
  const font = terminalFont.replace(/["\\]/g, "").trim();
  return {
    fontFamily: font ? `"${font}", ${OWN_FONTS}` : OWN_FONTS,
    fontSize: terminalSize,
    lineHeight,
    cursorStyle,
    cursorBlink,
  };
}

interface Keys {
  key: string;
  shiftKey: boolean;
  metaKey: boolean;
}

/** Whether the key sends what was typed instead of beginning a new line. */
export const sendsNow = ({ key, shiftKey, metaKey }: Keys, enterSends: boolean): boolean =>
  key === "Enter" && !shiftKey && (enterSends || metaKey);
