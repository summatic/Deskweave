import { ChannelIcon } from "../icons.tsx";
import type { Settings } from "./model.ts";

interface SlackRowProps {
  /** Null until it was read once. */
  slack: Settings | null;
  onOpen(kind: string, params?: object): void;
}

/** Slack itself in the list on the left. */
export function SlackRow({ slack, onOpen }: SlackRowProps) {
  return (
    <button className="quiet row work-row" onClick={() => onOpen("slack", slack?.agents.length ? undefined : { manage: true })}>
      <ChannelIcon />
      <span className="work-title">Slack</span>
      <span className="work-meta">{describe(slack)}</span>
    </button>
  );
}

function describe(slack: Settings | null): string {
  if (!slack?.team) return "연결 안 됨";
  return slack.enabled ? `채널 ${slack.channels.length}개` : "꺼짐";
}
