import { invoke } from "@tauri-apps/api/core";
import { getCurrentWebviewWindow } from "@tauri-apps/api/webviewWindow";
import { useMemo, useSyncExternalStore } from "react";
import { KAKAO } from "../kakao/model.ts";
import type { NewNote } from "../results/model.ts";
import type { Send } from "../slack/model.ts";
import { useListing } from "../work/listing.ts";
import type { Chat, FeedbackAction, Memory, Turn } from "./model.ts";

interface Connection {
  /** Whether this build of the app has a secretary at all. */
  connected: boolean;
}

let chat: Chat & Connection = {
  connected: false,
  secretary: { ready: false, model: null, problem: "비서에 연결하고 있습니다…", hold: null },
  turns: [],
  tasks: [],
  sends: [],
  answers: [],
  sides: [],
  topics: [],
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

async function act<T = void>(command: string, args: Record<string, unknown> = {}): Promise<T> {
  const answer = await invoke<T>(command, args);
  await refresh();
  return answer;
}

/** A file by the ID of the app's copy. */
type Sent = { id: string; name: string };

/** The same `requestId` twice is stored once, so sending again after an error is safe. */
export const send = (requestId: string, text: string, side: string | null, files: Sent[]) =>
  act<Turn>("chat_send", { requestId, text, side, files });
/** Begins a side chat with its first words. */
export const beginSide = (requestId: string, text: string, files: Sent[]) => act<Turn>("chat_side", { requestId, text, files });
export const closeSide = (side: string) => act("chat_close_side", { side });
export const adopt = (side: string, requestId: string, text: string) =>
  act<Turn>("chat_adopt", { side, requestId, text });
export const beginTopic = () => act("chat_topic");
export const readMemory = (side: string | null) => invoke<Memory>("chat_memory", { side });
export const forget = (side: string | null, note: string) => act("chat_forget", { side, note });
export const retryTurn = (turn: string) => act("chat_retry", { turn });
/** Lets the secretary read an agent's answer once more. */
export const hearAgain = (answer: string) => act("chat_hear_again", { answer });
export const lookAgain = () => act("chat_look_again", {});
export const retryTask = (task: string) => act("task_retry", { task });
export const cancelTask = (task: string) => act("task_cancel", { task });
export const giveFeedback = (task: string, action: FeedbackAction, comment: string) =>
  act("task_feedback", { task, action, comment });
export const addNote = (task: string, version: number, note: NewNote) =>
  act("task_note_add", { task, version, note });
/** Commits the applied changes, and with `pull` also sends them to GitHub. */
export const publish = (task: string, wanted: { branch: string; title: string; pull: { repo: string; base: string; body: string } | null }) =>
  act("task_publish", { task, wanted });
export const fixChecks = (task: string) => act("task_fix_checks", { task });
export const removeNote = (task: string, version: number, note: string) =>
  act("task_note_remove", { task, version, note });

/** The same `requestId` twice is sent once. What went wrong after it was recorded is in the answer. */
export const sendToAgent = (requestId: string, channel: string, agent: string, text: string) =>
  act<Send>("slack_send", { requestId, channel, agent, text });
export const decideSend = ({ id, channel }: Send, decision: "send" | "drop", text: string) =>
  act<Send>(channel === KAKAO ? "kakao_decide" : "slack_decide", { send: id, decision, text });

/** The tasks go by the user's own names for them. */
export function useChat(): Chat & Connection {
  const listing = useListing();
  const latest = useSyncExternalStore(
    (listener) => {
      listeners.add(listener);
      return () => listeners.delete(listener);
    },
    () => chat,
  );
  return useMemo(() => {
    const names = new Map(listing.map(({ item, name }) => [item, name]));
    return { ...latest, tasks: latest.tasks.map((task) => ({ ...task, title: names.get(`task:${task.id}`) ?? task.title })) };
  }, [latest, listing]);
}
