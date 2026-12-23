import { invoke } from "@tauri-apps/api/core";
import { TerminalView } from "./terminal.ts";
import { InputTrace } from "./trace.ts";

interface AccountStatus {
  claude: string;
  codex: string;
  warnings: string[];
}

const HISTORY_LINES = 2000;

const element = <T extends HTMLElement>(id: string) => document.getElementById(id) as T;
const notice = element("notice");
const host = element("terminal");
const hangulFix = element<HTMLInputElement>("hangul-fix");
const traceToggle = element<HTMLInputElement>("trace");
const copyTrace = element<HTMLButtonElement>("copy-trace");

function show(message: string): void {
  notice.textContent = message;
  notice.hidden = message === "";
}

const trace = new InputTrace(host, () => traceToggle.checked);
const view = new TerminalView(host, {
  hangulFix: () => hangulFix.checked,
  onSend: (text) => trace.sent(text),
  onClosed: (reason) => show(`터미널 연결이 끊겼습니다(${reason}). 창을 새로 고치면 다시 연결합니다.`),
  onError: show,
});

function onClick(id: string, action: () => Promise<string>): void {
  const button = element<HTMLButtonElement>(id);
  button.addEventListener("click", async () => {
    button.disabled = true;
    try {
      show(await action());
    } catch (error) {
      show(String(error));
    } finally {
      button.disabled = false;
      view.focus();
    }
  });
}

onClick("history", async () => {
  const text = await invoke<string>("read_history", { lines: HISTORY_LINES });
  await navigator.clipboard.writeText(text);
  return `최근 출력 ${text.split("\n").length}줄을 복사했습니다.`;
});

onClick("accounts", async () => {
  show("계정을 확인하고 있습니다…");
  const status = await invoke<AccountStatus>("account_status");
  return [
    `Claude Code: ${status.claude}`,
    `Codex: ${status.codex}`,
    ...status.warnings.map((warning) => `주의: ${warning}`),
  ].join("\n");
});

onClick("copy-trace", async () => {
  await navigator.clipboard.writeText(trace.text());
  return "입력 기록을 복사했습니다.";
});

traceToggle.addEventListener("change", () => {
  trace.clear();
  copyTrace.hidden = !traceToggle.checked;
  view.focus();
});
hangulFix.addEventListener("change", () => view.focus());

try {
  const info = await view.connect();
  document.documentElement.dataset.space = info.id;
  element("space").textContent = info.title;
  element("root").textContent = info.root;
} catch (error) {
  show(String(error));
}
