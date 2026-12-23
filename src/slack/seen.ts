import { getCurrentWebviewWindow } from "@tauri-apps/api/webviewWindow";
import type { ChannelAgent } from "./model.ts";

/** Both windows share the storage, so each has its own key. */
const key = () => `slack-seen:${getCurrentWebviewWindow().label}`;
const read = (): Record<string, string> => JSON.parse(localStorage.getItem(key()) ?? "{}");
const nameOf = ({ channel, id }: ChannelAgent) => `${channel}/${id}`;

/** Whether an agent has written since the user last had its channel on the screen. */
export const isUnread = (agent: ChannelAgent, last: string) => last > (read()[nameOf(agent)] ?? "");

export function markRead(agent: ChannelAgent, last: string): void {
  if (last && isUnread(agent, last)) localStorage.setItem(key(), JSON.stringify({ ...read(), [nameOf(agent)]: last }));
}
