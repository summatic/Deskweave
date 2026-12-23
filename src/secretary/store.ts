import { invoke } from "@tauri-apps/api/core";
import { getCurrentWebviewWindow } from "@tauri-apps/api/webviewWindow";
import { useSyncExternalStore } from "react";
import type { Send } from "../slack/model.ts";
import type { Chat, FeedbackAction } from "./model.ts";

interface Connection {
  /** Whether this build of the app has a secretary at all. */
  connected: boolean;
}

let chat: Chat & Connection = {
  connected: false,
  secretary: { ready: false, model: null, problem: "비서에 연결하고 있습니다…" },
  turns: [],
  tasks: [],
  sends: [],
};
const listeners = new Set<() => void>();

function set(next: Chat & Connection): void {
  chat = next;
  listeners.forEach((listener) => listener());
}

async function refresh(): Promise<void> {
  try {
    set({ ...(await invoke<Chat>("chat_open")), connected: true });
  } catch (error) {
    // Tauri's own words for a command that this build of the app does not have.
    const missing = String(error).includes("not found");
    const problem = missing ? "비서가 아직 연결되지 않았습니다. 이 버전에서는 대화를 보낼 수 없습니다." : String(error);
    set({ ...chat, connected: !missing, secretary: { ...chat.secretary, ready: false, problem } });
  }
}

export function startChat(): () => void {
  const stop = getCurrentWebviewWindow().listen("chat-changed", refresh);
  void stop.then(refresh);
  return () => void stop.then((stop) => stop());
}

async function act<T = void>(command: string, args: Record<string, unknown>): Promise<T> {
  const answer = await invoke<T>(command, args);
  await refresh();
  return answer;
}

/** The same `requestId` twice is stored once, so sending again after an error is safe. */
export const send = (requestId: string, text: string) => act("chat_send", { requestId, text });
export const retryTurn = (turn: string) => act("chat_retry", { turn });
export const retryTask = (task: string) => act("task_retry", { task });
export const cancelTask = (task: string) => act("task_cancel", { task });
export const giveFeedback = (task: string, action: FeedbackAction, comment: string) =>
  act("task_feedback", { task, action, comment });

/** The same `requestId` twice is sent once. What went wrong after it was recorded is in the answer. */
export const sendToAgent = (requestId: string, channel: string, agent: string, text: string) =>
  act<Send>("slack_send", { requestId, channel, agent, text });
export const decideSend = (send: string, decision: "send" | "drop", text: string) =>
  act<Send>("slack_decide", { send, decision, text });

export function useChat(): Chat & Connection {
  return useSyncExternalStore(
    (listener) => {
      listeners.add(listener);
      return () => listeners.delete(listener);
    },
    () => chat,
  );
}
