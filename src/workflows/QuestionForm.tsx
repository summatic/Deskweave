import { invoke } from "@tauri-apps/api/core";
import { useState } from "react";
import { Prose } from "../prose.tsx";
import type { Question } from "./model.ts";

interface QuestionFormProps {
  question: Question;
  /** Which node asks. */
  from?: string;
  onAnswered(): void;
}

/** One question of an agent. The run goes on once it is answered. */
export function QuestionForm({ question, from, onAnswered }: QuestionFormProps) {
  const [text, setText] = useState("");
  const [sending, setSending] = useState(false);
  const [error, setError] = useState("");
  const { title, text: body, options } = question.payload;
  const own = options.find((option) => option.modal);

  const answer = async (action: string) => {
    setSending(true);
    setError("");
    try {
      await invoke("workflow_answer", { id: question.id, action, value: text });
      onAnswered();
    } catch (cause) {
      setError(String(cause));
      setSending(false);
    }
  };
  return (
    <form
      className="card flow-question"
      data-state="feedback"
      onSubmit={(event) => {
        event.preventDefault();
        if (own) void answer(own.id);
      }}
    >
      <strong>
        {from && `${from}: `}
        {title}
      </strong>
      <Prose text={body} />
      <div className="flow-row">
        {options
          .filter((option) => option !== own)
          .map((option) => (
            <button key={option.id} type="button" disabled={sending} onClick={() => answer(option.id)}>
              {option.label}
            </button>
          ))}
      </div>
      <div className="flow-row">
        <input
          aria-label={own ? "직접 답하기" : "덧붙일 말"}
          placeholder={own ? "직접 답하기" : "덧붙일 말 (선택)"}
          value={text}
          maxLength={2000}
          onChange={(event) => setText(event.target.value)}
        />
        {own && <button disabled={sending || text.trim() === ""}>답 보내기</button>}
      </div>
      {error && <p className="error" role="alert">{error}</p>}
    </form>
  );
}
