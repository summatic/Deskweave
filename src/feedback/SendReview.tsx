import { useState } from "react";
import { ChannelIcon } from "../icons.tsx";
import { KAKAO } from "../kakao/model.ts";
import { decideSend } from "../secretary/store.ts";
import type { Send } from "../slack/model.ts";
import "./feedback.css";

const TITLES = { feedback: "보낼 글", failed: "보내지 못한 글", unknown: "보냈는지 모르는 글" };

interface SendReviewProps {
  send: Send;
  onOpen(kind: string, params: object): void;
}

/** A message to an agent outside that waits for the user, or that did not go out. */
export function SendReview({ send, onOpen }: SendReviewProps) {
  const [text, setText] = useState(send.text);
  const [sending, setSending] = useState(false);
  const [error, setError] = useState("");
  const waits = send.state === "feedback";
  const kakao = send.channel === KAKAO;

  const decide = async (decision: "send" | "drop") => {
    setSending(true);
    setError("");
    try {
      await decideSend(send, decision, text);
    } catch (cause) {
      setError(String(cause));
    } finally {
      setSending(false);
    }
  };
  return (
    <article className="card" data-state="feedback">
      <h3>{send.agent_name}에게 {TITLES[send.state as keyof typeof TITLES]}</h3>
      <p className="feedback-meta">
        {kakao ? "카카오톡 방" : `Slack #${send.channel_name}`}에 내 이름으로 올라가고, {kakao ? "방" : "채널"}에 있는 모두가 봅니다
      </p>
      {send.reason && <p className={waits ? "" : "error"}>{send.reason}</p>}
      {send.state === "unknown" && <p>이미 올라갔을 수 있습니다. {kakao ? "방" : "채널"}을 보고 없을 때만 다시 보내세요.</p>}
      <textarea
        aria-label={`${send.agent_name}에게 보낼 글`}
        className="feedback-text"
        rows={Math.min(10, Math.max(2, text.split("\n").length))}
        value={text}
        disabled={sending}
        onChange={(event) => setText(event.target.value)}
      />
      <div className="feedback-row">
        <button className="primary" disabled={sending || text.trim() === ""} onClick={() => decide("send")}>
          {sending ? "처리하는 중…" : waits ? "승인하고 보내기" : "다시 보내기"}
        </button>
        <button disabled={sending} onClick={() => decide("drop")}>
          {waits ? "보내지 않기" : "닫기"}
        </button>
        <button className="quiet" onClick={() => (kakao ? onOpen("kakao", {}) : onOpen("slack", { channel: send.channel, manage: false }))}>
          <ChannelIcon /> {kakao ? "카카오톡 보기" : "채널 보기"}
        </button>
      </div>
      {error && (
        <p className="error" role="alert">
          {error}
        </p>
      )}
    </article>
  );
}
