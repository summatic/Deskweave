import { Effect, getCurrentWindow } from "@tauri-apps/api/window";
import { useSyncExternalStore } from "react";
import { type Look, LOOKS, lookFor } from "./looks.ts";
import { stateColors, terminalColors, themeFor } from "./themes.ts";

export const SYSTEM = "system";

/** Both windows share this storage, and so the theme. */
const KEY = "theme";
const LOOK_KEY = "look";
const systemDark = window.matchMedia("(prefers-color-scheme: dark)");
const listeners = new Set<() => void>();
let choice = SYSTEM;
let theme = themeFor(choice, systemDark.matches);
let look = LOOKS[0];

function apply(): void {
  choice = localStorage.getItem(KEY) ?? SYSTEM;
  theme = themeFor(choice, systemDark.matches);
  look = lookFor(localStorage.getItem(LOOK_KEY));
  document.documentElement.dataset.look = look.id;
  const { style } = document.documentElement;
  style.colorScheme = theme.type;
  for (const [name, color] of Object.entries(theme.colors)) style.setProperty(`--${name}`, color);
  for (const [name, color] of Object.entries(stateColors(theme))) style.setProperty(`--state-${name}`, color);
  const [, red, green] = theme.ansi.split(" ");
  style.setProperty("--added", green);
  style.setProperty("--removed", red);
  listeners.forEach((listener) => listener());
}

/** Colours the window's own title bar. Null gives it, and the media query above, back to the system. */
function applyToWindow(): void {
  getCurrentWindow()
    .setTheme(choice === SYSTEM ? null : theme.type)
    .catch((error) => console.error("The window kept its old theme:", error));
}

/** Puts macOS's blurred desktop behind the page, or takes it away, so that a solid look costs nothing. */
function applyMaterial(): void {
  const window = getCurrentWindow();
  (look.seeThrough ? window.setEffects({ effects: [Effect.UnderWindowBackground] }) : window.clearEffects()).catch((error) =>
    console.error("The window kept its old material:", error),
  );
}

export function startTheme(): void {
  apply();
  applyToWindow();
  applyMaterial();
  systemDark.addEventListener("change", apply);
  // The other window changed it.
  window.addEventListener("storage", ({ key }) => {
    apply();
    if (key === LOOK_KEY) applyMaterial();
  });
}

export function chooseTheme(next: string): void {
  localStorage.setItem(KEY, next);
  apply();
  applyToWindow();
}

export function chooseLook(next: Look["id"]): void {
  localStorage.setItem(LOOK_KEY, next);
  apply();
  applyMaterial();
}

export function onThemeChange(listener: () => void): () => void {
  listeners.add(listener);
  return () => listeners.delete(listener);
}

export const useThemeChoice = () => useSyncExternalStore(onThemeChange, () => choice);
export const useLook = () => useSyncExternalStore(onThemeChange, () => look);

/** The current theme for xterm, with this window's thread colour as the cursor. */
export function terminalTheme() {
  const accent = document.documentElement.dataset.space === "work" ? theme.colors.work : theme.colors.personal;
  return {
    theme: terminalColors(theme, accent),
    // Programs that assume a dark terminal print white text. This keeps it readable on a light one.
    minimumContrastRatio: theme.type === "light" ? 4.5 : 1,
  };
}
