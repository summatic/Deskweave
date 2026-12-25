import { invoke } from "@tauri-apps/api/core";
import { useState } from "react";

interface ReviewFormProps {
  run: string;
  /** The attempt whose result it is about. */
  attempt: string;
  name: string;
  /** Already rejected. The user can still change that. */
  rejected: boolean;
  /** Why nothing can be decided yet, or an empty text. */
  blocked: string;
  /** Saves the workflow, so that the next nodes start with the newest edits. False if it cannot run. */
  onBefore?(): Promise<boolean>;
  onDecided(): void;
}

/** Whether a node's result is good enough for the nodes after it. */
export function ReviewForm({ run, attempt, name, rejected, blocked, onBefore, onDecided }: ReviewFormProps) {
  const [note, setNote] = useState("");
  const [sending, setSending] = useState(false);
  const [error, setError] = useState("");
  const off = sending || blocked !== "";

  const decide = async (verdict: "approve" | "revise" | "reject") => {
    setSending(true);
    setError("");
    try {
      if (onBefore && !(await onBefore())) return;
      await invoke("workflow_review", { run, attempt, verdict, note });
      onDecided();
    } catch (cause) {
      setError(String(cause));
    } finally {
      setSending(false);
    }
  };
  return (
    <form
      className="card flow-question"
      data-state="feedback"
      onSubmit={(event) => {
        event.preventDefault();
        void decide("revise");
      }}
    >
      <strong>{rejected ? `‘${name}’의 결과를 반려했습니다` : `‘${name}’의 결과를 승인할까요?`}</strong>
      <p>{blocked || (rejected ? "뒤 노드는 시작하지 않습니다. 마음이 바뀌면 다시 정할 수 있습니다." : "승인하면 뒤 노드가 이 결과로 이어서 일합니다.")}</p>
      <div className="flow-row">
        <button type="button" disabled={off} onClick={() => decide("approve")}>
          승인
        </button>
        {!rejected && (
          <button type="button" disabled={off} title="여기서 멈춥니다" onClick={() => decide("reject")}>
            반려
          </button>
        )}
      </div>
      <div className="flow-row">
        <input aria-label="고칠 점" placeholder="고칠 점" value={note} maxLength={4000} onChange={(event) => setNote(event.target.value)} />
        <button disabled={off || note.trim() === ""}>수정 지시</button>
      </div>
      {error && <p className="error" role="alert">{error}</p>}
    </form>
  );
}
