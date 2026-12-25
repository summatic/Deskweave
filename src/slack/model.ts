/** What src-tauri/src/slack answers, and how it is told to the user. No DOM here, for the tests. */

import { elapsed } from "../inbox/items.ts";
import type { State } from "../states.ts";

export interface Channel {
  id: string;
  name: string;
}

/** A bot, or an app that posts under a person's name. */
export interface Poster {
  id: string;
  name: string;
}

export interface ChannelAgent extends Poster {
  /** The ID of its channel. The same bot in two channels counts as two. */
  channel: string;
  /** The secretary's messages to it go out without approval. */
  automatic: boolean;
  /** What the user would give it. The secretary may propose it for that. Empty for nothing. */
  good_at: string;
}

export interface Settings {
  enabled: boolean;
  team: string | null;
  channels: Channel[];
  agents: ChannelAgent[];
  /** The Slack user in whose name messages are sent. Null if sending is not connected. */
  sender: string | null;
  status: {
    connection: "none" | "off" | "checking" | "connected" | "lost";
    problem: string | null;
    /** By channel ID. `last` has Slack's time of each agent's last message, by the agent's ID. */
    channels: Record<string, { problem: string | null; last: Record<string, string> }>;
  };
}

/** A message to an agent in a channel. */
export interface Send {
  id: string;
  author: "user" | "secretary";
  /** The secretary's turn that it was written with. */
  turn: string | null;
  /** The earlier version that it took the place of. */
  replaces: string | null;
  channel: string;
  channel_name: string;
  agent: string;
  agent_name: string;
  text: string;
  at: number;
  state: "new" | "feedback" | "sending" | "sent" | "failed" | "unknown" | "dropped";
  /** Went out by the user's rule, without a decision about this one. */
  automatic: boolean;
  /** Why it waits or did not go out. */
  reason: string | null;
  link: string | null;
}

/** What an agent wrote below a message of the secretary, and what the secretary told of it. */
export interface Answer {
  id: string;
  send: string;
  /** In Slack's own markup. */
  text: string;
  at: number;
  /** Waits until the secretary has read it. */
  state: "waiting" | "done" | "failed";
  error: string | null;
  report: string | null;
}

export const SEND_NAMES: Record<Send["state"], string> = {
  new: "확인 중",
  feedback: "승인 대기",
  sending: "보내는 중",
  sent: "보냄",
  failed: "보내지 못함",
  unknown: "보냈는지 모름",
  dropped: "보내지 않음",
};

export const SEND_STATES: Record<Send["state"], State> = {
  new: "waiting",
  feedback: "feedback",
  sending: "running",
  sent: "done",
  failed: "failed",
  unknown: "failed",
  dropped: "waiting",
};

const OPEN: Send["state"][] = ["feedback", "failed", "unknown"];

/** Messages that stand still until the user decides. */
export const sendsToReview = (sends: Send[]) => sends.filter(({ state }) => OPEN.includes(state));

/** The messages written with a turn, each as the version that took its place last. */
export function sendsOfTurn(sends: Send[], turn: string): Send[] {
  const latest = (send: Send): Send => {
    const next = sends.find(({ replaces }) => replaces === send.id);
    return next ? latest(next) : send;
  };
  return sends.filter((send) => send.turn === turn).map(latest);
}

/** Slack does not tell whether a bot is running, so this is only about the channel. */
export interface Reach {
  state: "connected" | "checking" | "off" | "lost";
  label: string;
  problem: string | null;
}

export function reachOf({ status }: Settings, channel: string): Reach {
  const known = status.channels[channel];
  switch (status.connection) {
    case "none":
      return { state: "off", label: "연결 안 됨", problem: null };
    case "off":
      return { state: "off", label: "꺼짐", problem: null };
    case "lost":
      return { state: "lost", label: "끊김", problem: status.problem };
    case "connected":
      if (known?.problem) return { state: "lost", label: "끊김", problem: known.problem };
      if (known) return { state: "connected", label: "연결됨", problem: null };
  }
  return { state: "checking", label: "확인 중", problem: null };
}

export const lastWritten = ({ status }: Settings, { channel, id }: ChannelAgent): string =>
  status.channels[channel]?.last[id] ?? "";

export function describeLast(ts: string, now: number): string {
  if (!ts) return "최근 글 없음";
  const time = elapsed(Number(ts) * 1000, now);
  return time === "방금" ? time : `${time} 전`;
}

export const channelName = ({ channels }: Settings, id: string) => channels.find((channel) => channel.id === id)?.name ?? id;
