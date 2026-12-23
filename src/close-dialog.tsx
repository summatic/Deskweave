import { useEffect, useRef } from "react";
import type { CloseQuestion } from "./pane.ts";

interface CloseDialogProps {
  question: CloseQuestion;
  onAnswer(close: boolean): void;
  notify(message: string): void;
}

/** Asks before a pane closes over something that still runs. */
export function CloseDialog({ question, onAnswer, notify }: CloseDialogProps) {
  const dialog = useRef<HTMLDialogElement>(null);
  useEffect(() => dialog.current!.showModal(), []);

  const end = async () => {
    try {
      await question.end();
      onAnswer(true);
    } catch (error) {
      notify(String(error));
      onAnswer(false);
    }
  };
  return (
    <dialog ref={dialog} className="close-dialog" aria-label="닫기 전 확인" onCancel={() => onAnswer(false)}>
      <p>{question.text}</p>
      <div>
        <button autoFocus onClick={() => onAnswer(false)}>
          취소
        </button>
        <button onClick={() => onAnswer(true)}>화면에서만 닫기</button>
        <button onClick={end}>{question.endLabel}</button>
      </div>
    </dialog>
  );
}
