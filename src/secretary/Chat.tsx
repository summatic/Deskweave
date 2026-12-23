import { invoke } from "@tauri-apps/api/core";
import { type FormEvent, type KeyboardEvent, useEffect, useRef, useState } from "react";
import { AgentIcon, CloseIcon, SendIcon } from "../icons.tsx";
import type { Item } from "../inbox/items.ts";
import { markSeen } from "../inbox/store.ts";
import { StateMark, StateName } from "../state.tsx";
import { SEND_NAMES, SEND_STATES, type Send, sendsOfTurn } from "../slack/model.ts";
import { canCancel, STAGE_NAMES, type Task, type Turn } from "./model.ts";
import { cancelTask, retryTask, retryTurn, send, useChat } from "./store.ts";
import "./chat.css";

interface ChatProps {
  /** How many things wait for the user's decision. */
  waiting: number;
  /** Runs that failed and that the user has not looked at. */
  failed: Item[];
  onOpen(kind: string, params: object): void;
  onFeedback(): void;
  notify(message: string): void;
}

const clock = new Intl.DateTimeFormat("ko", { hour: "2-digit", minute: "2-digit", hour12: false });
const day = new Intl.DateTimeFormat("ko", { month: "long", day: "numeric", weekday: "short" });

/** The conversation with the secretary. It stays mounted, whatever else is open. */
export function Chat(props: ChatProps) {
  const { secretary, turns, tasks, sends } = useChat();
  const end = useRef<HTMLDivElement>(null);
  const last = turns.at(-1);
  useEffect(() => {
    end.current?.scrollIntoView({ block: "end" });
  }, [last?.id, last?.state]);

  return (
    <section className="chat" aria-label="비서 대화">
      <LookNow {...props} />
      <div className="chat-turns">
        {turns.length === 0 && (
          <div className="chat-start">
            <AgentIcon />
            <h1>비서</h1>
            <p>
              {secretary.ready
                ? "할 일을 적으면 비서가 작업을 나눠 맡기고 결과를 가져옵니다."
                : secretary.problem}
            </p>
            {!secretary.ready && (
              <p>그동안 워크플로우, 맡긴 작업, 터미널은 왼쪽 작업 목록에서 쓸 수 있습니다.</p>
            )}
          </div>
        )}
        <div className="chat-log">
          {turns.map((turn, index) => (
            <div key={turn.id}>
              {day.format(turn.at) !== (index > 0 && day.format(turns[index - 1].at)) && (
                <div className="chat-day">{day.format(turn.at)}</div>
              )}
              <TurnView turn={turn} task={tasks.find(({ id }) => id === turn.task)} sends={sendsOfTurn(sends, turn.id)} {...props} />
            </div>
          ))}
          <div ref={end} />
        </div>
      </div>
      <Composer problem={secretary.ready ? "" : (secretary.problem ?? "비서가 준비되지 않았습니다.")} />
    </section>
  );
}

const SHOWN_FAILURES = 3;

/** Hidden when there is nothing to look at. */
function LookNow({ waiting, failed, onOpen, onFeedback }: ChatProps) {
  if (waiting + failed.length === 0) return null;
  return (
    <div className="look-now" role="region" aria-label="지금 확인할 것">
      <h2>지금 확인할 것</h2>
      {waiting > 0 && (
        <button onClick={onFeedback}>
          <StateMark state="feedback" />
          피드백 대기 {waiting}개
        </button>
      )}
      {failed.slice(0, SHOWN_FAILURES).map((item) => (
        <div key={item.id} className="look-row">
          <button
            onClick={() => {
              markSeen(item);
              onOpen(item.open.kind, item.open.params);
            }}
          >
            <StateMark state="failed" />
            <span>{item.title || item.agent}</span>
            <StateName state="failed" />
          </button>
          <button aria-label={`${item.title} 확인함`} title="확인함" onClick={() => markSeen(item)}>
            <CloseIcon />
          </button>
        </div>
      ))}
      {failed.length > SHOWN_FAILURES && <p>실패한 작업이 {failed.length - SHOWN_FAILURES}개 더 있습니다.</p>}
    </div>
  );
}

function TurnView({ turn, task, sends, ...props }: { turn: Turn; task?: Task; sends: Send[] } & ChatProps) {
  const { onOpen, onFeedback, notify } = props;
  const run = (action: Promise<void>) => void action.catch((error) => notify(String(error)));
  return (
    <article className="turn" data-from={turn.from}>
      <header>
        <strong>{turn.from === "user" ? "나" : "비서"}</strong> <time>{clock.format(turn.at)}</time>
      </header>
      <p>{turn.text}</p>
      {turn.from === "user" && turn.state === "waiting" && <p className="turn-state">답을 쓰고 있습니다…</p>}
      {turn.state === "failed" && (
        <p className="turn-state" role="alert">
          답을 받지 못했습니다. {turn.error} <button onClick={() => run(retryTurn(turn.id))}>다시 보내기</button>
        </p>
      )}
      {task && (
        <div className="task-card" data-state={task.state}>
          <div>
            <StateMark state={task.state} />
            <strong>{task.title}</strong>
            <StateName state={task.state} />
          </div>
          {task.state === "running" && task.stage && <p>{STAGE_NAMES[task.stage]}</p>}
          {task.result && <p>{task.result.conclusion}</p>}
          {task.result?.applied && <p>원본 폴더에 적용했습니다. 커밋은 직접 해 주세요.</p>}
          {task.error && <p className="task-error">{task.error}</p>}
          <div>
            {task.workflow && (
              <button
                onClick={() => onOpen("workflows", { workflow: task.workflow, ...(task.run && { view: "run", run: task.run }) })}
              >
                워크플로우 보기
              </button>
            )}
            {task.result && (
              <button onClick={() => onOpen("artifacts", { path: task.result!.artifact.path })}>결과 보기</button>
            )}
            {task.result?.applied && task.folder && (
              <button onClick={() => onOpen("changes", { folder: task.folder })}>적용한 변경 보기</button>
            )}
            {task.state === "feedback" && <button onClick={onFeedback}>피드백 주기</button>}
            {task.state === "failed" && <button onClick={() => run(retryTask(task.id))}>다시 실행</button>}
            {canCancel(task) && (
              <button onClick={() => run(cancelTask(task.id))}>멈추기</button>
            )}
          </div>
        </div>
      )}
      {sends.map((send) => (
        <div key={send.id} className="task-card" data-state={SEND_STATES[send.state]}>
          <div>
            <StateMark state={SEND_STATES[send.state]} />
            <strong>{send.agent_name}에게</strong>
            <span>
              {SEND_NAMES[send.state]}
              {send.automatic && " · 자동"}
            </span>
          </div>
          <p className="send-text">{send.text}</p>
          {send.reason && send.state !== "dropped" && <p>{send.reason}</p>}
          <div>
            {["feedback", "failed", "unknown"].includes(send.state) && <button onClick={onFeedback}>확인하기</button>}
            {send.link && <button onClick={() => run(invoke("open_link", { url: send.link }))}>Slack에서 보기</button>}
          </div>
        </div>
      ))}
    </article>
  );
}

function Composer({ problem }: { problem: string }) {
  const [text, setText] = useState("");
  const [sending, setSending] = useState(false);
  const [error, setError] = useState("");
  /** Kept until the text has arrived, so that a second try cannot store it twice. */
  const request = useRef("");
  const blocked = problem !== "" || sending || text.trim() === "";

  const submit = async (event?: FormEvent) => {
    event?.preventDefault();
    if (blocked) return;
    request.current ||= crypto.randomUUID();
    setSending(true);
    setError("");
    try {
      await send(request.current, text.trim());
      request.current = "";
      setText("");
    } catch (cause) {
      setError(`보내지 못했습니다. ${cause}`);
    } finally {
      setSending(false);
    }
  };
  const onKeyDown = (event: KeyboardEvent) => {
    // WebKit ends a composition before the Enter that ended it, and marks that key as 229.
    if (event.key !== "Enter" || event.shiftKey || event.nativeEvent.isComposing || event.keyCode === 229) return;
    event.preventDefault();
    void submit();
  };
  return (
    <form className="composer" onSubmit={submit}>
      <div>
        <textarea
          aria-label="비서에게 보낼 말"
          placeholder={problem ? "비서가 연결되면 보낼 수 있습니다" : "비서에게 할 일을 적어 주세요"}
          rows={2}
          value={text}
          readOnly={sending}
          onChange={(event) => {
            request.current = "";
            setText(event.target.value);
          }}
          onKeyDown={onKeyDown}
        />
        <button aria-label="보내기" title={problem || "보내기 (Enter)"} disabled={blocked}>
          <SendIcon />
        </button>
      </div>
      {error && <p role="alert">{error}</p>}
    </form>
  );
}
