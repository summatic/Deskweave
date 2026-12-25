import { useEffect, useState } from "react";
import { CloseIcon } from "../icons.tsx";
import { type Memory, NOTE_KINDS } from "./model.ts";
import { forget, readMemory, useChat } from "./store.ts";

export const turnElement = (turn: string) => `turn-${turn}`;

const showTurn = (turn: string) =>
  document.getElementById(turnElement(turn))?.scrollIntoView({ block: "center", behavior: "smooth" });

/** Read again whenever the conversation changes. */
export function useMemory(side: string | null, wanted: boolean): Memory | undefined {
  const chat = useChat();
  const [memory, setMemory] = useState<{ side: string | null; memory: Memory }>();
  useEffect(() => {
    if (!wanted) return;
    let stale = false;
    readMemory(side).then(
      (memory) => !stale && setMemory({ side, memory }),
      // The conversation itself shows why the records cannot be read.
      () => !stale && setMemory(undefined),
    );
    return () => {
      stale = true;
    };
  }, [chat, side, wanted]);
  return wanted && memory?.side === side ? memory.memory : undefined;
}

interface MemoryPanelProps {
  memory?: Memory;
  side: string | null;
  onClose(): void;
  run(action: Promise<unknown>): void;
}

/** What is summarised and what goes to the secretary word for word. */
export function MemoryPanel({ memory, side, onClose, run }: MemoryPanelProps) {
  return (
    <div className="memory" role="region" aria-label="비서의 기억">
      <header>
        <h2>비서의 기억</h2>
        <button className="quiet" aria-label="기억 닫기" onClick={onClose}>
          <CloseIcon />
        </button>
      </header>
      {memory && <MemoryView memory={memory} onForget={(note) => run(forget(side, note))} />}
    </div>
  );
}

function MemoryView({ memory, onForget }: { memory: Memory; onForget(note: string): void }) {
  const { digest, summarised, verbatim, verbatim_from, left_out, problem } = memory;
  return (
    <>
      <p>
        {summarised > 0 && `지난 말 ${summarised}개는 아래 내용으로만 전달합니다. `}
        최근 말 {verbatim}개는 원문 그대로 전달합니다.{" "}
        {summarised > 0 && verbatim_from && <button onClick={() => showTurn(verbatim_from)}>원문이 시작하는 곳 보기</button>}
      </p>
      {problem && (
        <p className="error" role="alert">
          대화를 정리하지 못해 원문으로 전달하고 있습니다. 다음 답 뒤에 다시 시도합니다. {problem}
        </p>
      )}
      {left_out > 0 && <p className="error">너무 길어서 오래된 말 {left_out}개는 전달하지 못합니다.</p>}
      {digest && (
        <>
          {NOTE_KINDS.map(([kind, name]) => {
            const notes = digest.notes.filter((note) => note.kind === kind);
            if (notes.length === 0) return null;
            return (
              <section key={kind}>
                <h3>{name}</h3>
                <ul>
                  {notes.map(({ id, text, quote, turn }) => (
                    <li key={id}>
                      <div>
                        {text}
                        <button className="quiet quote" title="이 말을 한 곳 보기" onClick={() => showTurn(turn)}>
                          “{quote}”
                        </button>
                      </div>
                      <button
                        className="quiet"
                        aria-label={`${text} 기억에서 빼기`}
                        title="기억에서 빼기. 대화 원문은 남습니다"
                        onClick={() => onForget(id)}
                      >
                        <CloseIcon />
                      </button>
                    </li>
                  ))}
                </ul>
              </section>
            );
          })}
          {digest.gist && (
            <section>
              <h3>요약</h3>
              <p className="gist">{digest.gist}</p>
            </section>
          )}
          {digest.closed.length > 0 && (
            <section>
              <h3>마지막 정리에서 끝난 것</h3>
              <ul>
                {digest.closed.map(({ note, reason }) => (
                  <li key={note.id}>
                    <div>
                      <s>{note.text}</s> {reason}
                    </div>
                  </li>
                ))}
              </ul>
            </section>
          )}
        </>
      )}
    </>
  );
}
