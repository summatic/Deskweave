import { mockIPC, mockWindows } from "@tauri-apps/api/mocks";
import { defaultLayout, opened, type Place } from "../../src/layout.ts";
import { answers } from "./answers.ts";

/**
 * Lets the app's own modules run in a browser, with made-up answers in place of the core. The address says what to show:
 * `?space=work&theme=cotton&place=right&open=workflows&params={"workflow":"w1"}`.
 */
const asked = new URLSearchParams(location.search);
const space = asked.get("space") === "work" ? "work" : "personal";
const kind = asked.get("open");

// Each page keeps its own, because the pages side by side would otherwise take over each other's theme.
const kept = new Map([
  ["theme", asked.get("theme") ?? "system"],
  ["look", asked.get("look") ?? "glass"],
]);
Object.defineProperty(window, "localStorage", {
  value: {
    getItem: (key: string) => kept.get(key) ?? null,
    setItem: (key: string, value: string) => void kept.set(key, value),
    removeItem: (key: string) => void kept.delete(key),
  },
});
document.documentElement.dataset.space = space;

// The conversation scrolls to its end, which would also scroll the page that shows this one in a frame.
const scroll = Element.prototype.scrollIntoView;
Element.prototype.scrollIntoView = function (options) {
  const around = parent.document.querySelector("#pages");
  const top = around?.scrollTop;
  scroll.call(this, options);
  if (around) around.scrollTop = top!;
};

mockWindows(space);
mockIPC(
  (command, args) => {
    if (command === "load_layout") {
      const layout = defaultLayout();
      layout.work.place = (asked.get("place") as Place | null) ?? "bottom";
      return kind ? opened(layout, kind, JSON.parse(asked.get("params") ?? "{}")) : layout;
    }
    // Moving or colouring the window means nothing here.
    if (command === "save_layout" || command.startsWith("plugin:window|")) return null;
    const answer = answers[command];
    if (!answer) throw `미리보기에는 없는 동작입니다: ${command}`;
    return answer({ ...(args as object), space });
  },
  { shouldMockEvents: true },
);
