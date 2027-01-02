import { invoke } from "@tauri-apps/api/core";
import { type ClipboardEvent, type FormEvent, Fragment, type KeyboardEvent, useEffect, useRef, useState } from "react";
import { TaskProgress } from "../activity/TaskProgress.tsx";
import { SendReview } from "../feedback/SendReview.tsx";
import { TaskDecision } from "../feedback/TaskDecision.tsx";
import { AgentIcon, AttachIcon, CloseIcon, PlusIcon, SendIcon } from "../icons.tsx";
import WorkflowAnswer from "../inbox/answers/workflows.tsx";
import { type Item, questionsOf } from "../inbox/items.ts";
import { markSeen, useInbox } from "../inbox/store.ts";
import { Prose } from "../prose.tsx";
import { Publish } from "../publish/Publish.tsx";
import { StateMark, StateName } from "../state.tsx";
import { SEND_NAMES, SEND_STATES, type Answer, type Send, sendsOfTurn, sendsToReview } from "../slack/model.ts";
import { plainText } from "../slack/text.ts";
import { sendsNow, useUiSettings } from "../ui-settings.ts";
import { drop, pasted, pick, PickedFiles, type Picked, SentFiles, upload, useDrop } from "./files.tsx";
import { MemoryPanel, turnElement, useMemory } from "./Memory.tsx";
import { canBeginTopic, canCancel, choiceName, handoverText, type Hold, holdText, type Side, STAGE_NAMES, type Task, type Turn, turnsOf } from "./model.ts";
import { adopt, beginSide, beginTopic, cancelTask, closeSide, hearAgain, lookAgain, retryTask, retryTurn, send, useChat } from "./store.ts";
import "./chat.css";

interface ChatProps {
  /** How many things wait for the user's decision, if they are not on the screen already. */
  waiting: number;
  /** Runs that failed and that the user has not looked at. */
  failed: Item[];
  onOpen(kind: string, params: object): void;
  onFeedback(): void;
  notify(message: string): void;
}

const clock = new Intl.DateTimeFormat("ko-KR", { hour: "2-digit", minute: "2-digit", hour12: false });
const day = new Intl.DateTimeFormat("ko-KR", { month: "long", day: "numeric", weekday: "short" });

/** The tab of a side chat that has no words yet. */
const NEW_SIDE = "new";

/** The conversation with the secretary. */
export function Chat(props: ChatProps) {
  const chat = useChat();
  const { secretary, tasks, sends, answers, sides, topics } = chat;
  /** A side chat's ID, or null for the main conversation. */
  const [place, setPlace] = useState<string | null>(null);
  const [remembering, setRemembering] = useState(false);
  const questions = questionsOf(useInbox().items);
  const memory = useMemory(place === NEW_SIDE ? null : place, remembering);
  const turns = turnsOf(chat.turns, place);
  const side = sides.find(({ id }) => id === place);
  const end = useRef<HTMLDivElement>(null);
  const last = turns.at(-1);
  useEffect(() => {
    end.current?.scrollIntoView({ block: "end" });
  }, [place, last?.id, last?.state]);
  const run = (action: Promise<unknown>) => void action.catch((error) => props.notify(String(error)));

  return (
    <section className="chat" aria-label="비서 대화">
      <LookNow {...props} />
      <div className="chat-bar">
        <div className="chat-places" role="group" aria-label="대화 고르기">
          <button className="quiet" aria-pressed={place === null} onClick={() => setPlace(null)}>
            본 대화
          </button>
          {sides
            .filter(({ id, closed }) => !closed || id === place)
            .map(({ id, title, closed }) => (
              <span key={id} className="chat-place">
                <button className="quiet" aria-pressed={place === id} title={title} onClick={() => setPlace(id)}>
                  {title}
                </button>
                <button
                  className="quiet"
                  aria-label={`${title} 닫기`}
                  title="닫기. 나눈 말은 남습니다"
                  onClick={() => {
                    if (place === id) setPlace(null);
                    if (!closed) run(closeSide(id));
                  }}
                >
                  <CloseIcon />
                </button>
              </span>
            ))}
          <button
            className="quiet"
            aria-pressed={place === NEW_SIDE}
            title="본 대화를 아는 채로 다른 이야기를 따로 합니다"
            onClick={() => setPlace(NEW_SIDE)}
          >
            <PlusIcon /> 사이드 대화
          </button>
        </div>
        <button className="quiet" aria-pressed={remembering} title="비서가 이 대화에서 무엇을 기억하는지 봅니다" onClick={() => setRemembering(!remembering)}>
          기억
        </button>
        <button
          className="quiet"
          disabled={!canBeginTopic(chat)}
          title="지난 대화를 접어 둡니다. 결정, 남은 일, 진행 중인 작업은 계속 기억합니다"
          onClick={() => {
            setPlace(null);
            run(beginTopic());
          }}
        >
          새 주제
        </button>
      </div>
      {remembering && place !== NEW_SIDE && (
        <MemoryPanel memory={memory} side={place} onClose={() => setRemembering(false)} run={run} />
      )}
      <div className="chat-turns">
        {turns.length === 0 && place === null && (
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
        {place === NEW_SIDE && <SideStart sides={sides} onPlace={setPlace} />}
        <div className="chat-log">
          {turns.map((turn, index) => (
            <div key={turn.id} id={turnElement(turn.id)}>
              {day.format(turn.at) !== (index > 0 && day.format(turns[index - 1].at)) && (
                <div className="chat-day">{day.format(turn.at)}</div>
              )}
              {remembering && index > 0 && memory?.verbatim_from === turn.id && (
                <div className="chat-mark">여기부터 원문 그대로 비서에게 전달합니다</div>
              )}
              <TurnView
                turn={turn}
                task={tasks.find(({ id }) => id === turn.task)}
                questions={questions}
                sends={sendsOfTurn(sends, turn.id)}
                answers={answers}
                adopted={sides.find(({ id }) => id === turn.adopted)}
                hold={secretary.hold}
                onPlace={setPlace}
                {...props}
              />
              {topics.some(({ after }) => after === turn.id) && (
                <div className="chat-mark" title="지난 대화는 지워지지 않고, 비서에게 전달하지 않을 뿐입니다">
                  새 주제
                </div>
              )}
            </div>
          ))}
          <div ref={end} />
        </div>
      </div>
      {side && <Adopt key={`adopt-${side.id}`} side={side.id} turns={turns} onDone={() => setPlace(null)} />}
      <Composer
        key={`write-${place}`}
        place={place}
        problem={secretary.ready ? "" : (secretary.problem ?? "비서가 준비되지 않았습니다.")}
        onSend={async (request, text, files) => {
          if (place === NEW_SIDE) setPlace((await beginSide(request, text, files)).side);
          else await send(request, text, place, files);
        }}
      />
    </section>
  );
}

function SideStart({ sides, onPlace }: { sides: Side[]; onPlace(side: string): void }) {
  const closed = sides.filter((side) => side.closed).reverse();
  return (
    <div className="chat-start">
      <h1>사이드 대화</h1>
      <p>비서는 본 대화를 아는 채로 답합니다. 여기서 한 말은 본 대화에 섞이지 않습니다.</p>
      <p>쓸 만한 결론이 나오면 본 대화로 가져갈 수 있습니다.</p>
      {closed.length > 0 && (
        <div className="chat-closed">
          <h2>닫은 대화</h2>
          {closed.map(({ id, title }) => (
            <button key={id} className="quiet" onClick={() => onPlace(id)}>
              {title}
            </button>
          ))}
        </div>
      )}
    </div>
  );
}

/** Takes a conclusion of a side chat to the main conversation. */
function Adopt({ side, turns, onDone }: { side: string; turns: Turn[]; onDone(): void }) {
  const [text, setText] = useState<string>();
  const [error, setError] = useState("");
  const request = useRef("");
  const answer = turns.filter(({ from }) => from === "secretary").at(-1);
  if (text === undefined)
    return (
      <div className="adopt">
        <button disabled={!answer} onClick={() => setText(answer!.text)}>
          결론을 본 대화로 가져가기
        </button>
      </div>
    );
  const submit = async (event: FormEvent) => {
    event.preventDefault();
    request.current ||= crypto.randomUUID();
    try {
      await adopt(side, request.current, text.trim());
      onDone();
    } catch (cause) {
      setError(`가져가지 못했습니다. ${cause}`);
    }
  };
  return (
    <form className="adopt" onSubmit={submit}>
      <label>
        본 대화에 남길 결론
        <textarea
          rows={4}
          value={text}
          onChange={(event) => {
            request.current = "";
            setText(event.target.value);
          }}
        />
      </label>
      {error && <p className="error" role="alert">{error}</p>}
      <div>
        <button disabled={text.trim() === ""}>가져가기</button>
        <button type="button" onClick={() => setText(undefined)}>
          취소
        </button>
      </div>
    </form>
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
        <button className="quiet" onClick={onFeedback}>
          <StateMark state="feedback" />
          피드백 대기 {waiting}개
        </button>
      )}
      {failed.slice(0, SHOWN_FAILURES).map((item) => (
        <div key={item.id} className="look-row">
          <button
            className="quiet"
            onClick={() => {
              markSeen(item);
              onOpen(item.open.kind, item.open.params);
            }}
          >
            <StateMark state="failed" />
            <span>{item.title || item.agent}</span>
            <StateName state="failed" />
          </button>
          <button className="quiet" aria-label={`${item.title} 확인함`} title="확인함" onClick={() => markSeen(item)}>
            <CloseIcon />
          </button>
        </div>
      ))}
      {failed.length > SHOWN_FAILURES && <p>실패한 작업이 {failed.length - SHOWN_FAILURES}개 더 있습니다.</p>}
    </div>
  );
}

interface TurnViewProps extends ChatProps {
  turn: Turn;
  task?: Task;
  /** What agents asked, of which those of the task are shown. */
  questions: Item[];
  /** What it wrote to agents outside. */
  sends: Send[];
  answers: Answer[];
  /** The side chat that the user took this from. */
  adopted?: Side;
  /** Why the secretary cannot answer now. */
  hold: Hold | null;
  onPlace(side: string): void;
}

function TurnView({ turn, task, questions, sends, answers, adopted, hold, onPlace, onOpen, onFeedback, notify }: TurnViewProps) {
  const run = (action: Promise<void>) => void action.catch((error) => notify(String(error)));
  const decides = task?.state === "feedback" && task.result !== null;
  const asked = questions.filter(({ open }) => task?.state === "feedback" && !decides && open.kind === "workflows" && open.params.run === task.run);
  const reviewed = sendsToReview(sends);
  const answersTo = (send: Send) =>
    answers
      .filter((answer) => answer.send === send.id)
      .map((answer) => <AnswerView key={answer.id} answer={answer} from={send.agent_name} run={run} />);
  return (
    <article className="turn" data-from={turn.from}>
      <header>
        <strong>{turn.from === "user" ? "나" : "비서"}</strong> <time>{clock.format(turn.at)}</time>
        {turn.by && <span className="turn-by">{choiceName(turn.by)}</span>}
      </header>
      {adopted && (
        <p className="turn-state muted">
          사이드 대화에서 가져온 결론 <button onClick={() => onPlace(adopted.id)}>{adopted.title}</button>
        </p>
      )}
      {turn.text && <Prose text={turn.text} asTyped={turn.from === "user" && !turn.adopted} />}
      {turn.files && <SentFiles files={turn.files} run={run} />}
      {turn.from === "user" && turn.state === "waiting" && !hold && <p className="turn-state muted">답을 쓰고 있습니다…</p>}
      {turn.from === "user" && turn.state === "waiting" && hold && (
        <p className="turn-state muted" role="status">
          응답 대기. {holdText(hold)} <button onClick={() => run(lookAgain())}>지금 확인</button>
        </p>
      )}
      {turn.state === "failed" && (
        <p className="turn-state error" role="alert">
          답을 받지 못했습니다. {turn.error} <button onClick={() => run(retryTurn(turn.id))}>다시 보내기</button>
        </p>
      )}
      {task && (
        <div className="card task-card" data-state={task.state}>
          <div>
            <StateMark state={task.state} />
            <strong>{task.title}</strong>
            <StateName state={task.state} />
          </div>
          {task.stage === "running" && task.run ? (
            <TaskProgress key={task.run} run={task.run} fallback={STAGE_NAMES.running} />
          ) : (
            task.state === "running" && task.stage && <p>{STAGE_NAMES[task.stage]}</p>
          )}
          {task.hold && <p role="status">인수 대기. {holdText(task.hold)}</p>}
          {task.handovers.length > 0 && (
            <p className="task-handover" title={task.handovers.map(({ reason }) => reason).join("\n")}>
              {handoverText(task.handovers)}
            </p>
          )}
          {(task.saved || task.why) && (
            <p className="task-handover">
              {task.saved && `저장된 워크플로우 ‘${task.saved}’로 합니다. `}
              {task.why}
            </p>
          )}
          {task.moved.map((text) => (
            <p key={text} className="task-handover">
              {text}
            </p>
          ))}
          {decides && <TaskDecision task={task} onOpen={onOpen} />}
          {!decides && task.result && <Prose text={task.result.conclusion} />}
          <Publish task={task} />
          {!decides && task.error && <p className="error">{task.error}</p>}
          <div>
            {/* What to do next has a frame, and what can be looked at has none. */}
            {task.state === "feedback" && !decides && asked.length === 0 && <button onClick={onFeedback}>피드백 주기</button>}
            {task.state === "failed" && <button onClick={() => run(retryTask(task.id))}>다시 실행</button>}
            {task.hold && <button onClick={() => run(lookAgain())}>지금 확인</button>}
            {canCancel(task) && (
              <button onClick={() => run(cancelTask(task.id))}>멈추기</button>
            )}
            {!decides && task.versions > 0 && (
              <button className="quiet" onClick={() => onOpen("task-result", { task: task.id })}>
                {task.result ? "결과 보기" : "이전 결과 보기"}
              </button>
            )}
            {task.result?.applied && task.folder && (
              <button className="quiet" onClick={() => onOpen("changes", { folder: task.folder })}>적용한 변경 보기</button>
            )}
            {!decides && task.workflow && (
              <button
                className="quiet"
                onClick={() => onOpen("workflows", { workflow: task.workflow, ...(task.run && { view: "run", run: task.run }) })}
              >
                워크플로우 보기
              </button>
            )}
          </div>
        </div>
      )}
      {asked.map((item) => (
        <WorkflowAnswer key={item.id} item={item} />
      ))}
      {sends.map((send) => reviewed.includes(send) ? (
        <Fragment key={send.id}>
          <SendReview send={send} onOpen={onOpen} />
          {answersTo(send)}
        </Fragment>
      ) : (
        <div key={send.id} className="card task-card" data-state={SEND_STATES[send.state]}>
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
            {send.link && <button onClick={() => run(invoke("open_link", { url: send.link }))}>Slack에서 보기</button>}
          </div>
          {answersTo(send)}
        </div>
      ))}
    </article>
  );
}

/** What an agent outside answered, in the secretary's words and in its own. */
function AnswerView({ answer, from, run }: { answer: Answer; from: string; run(action: Promise<void>): void }) {
  return (
    <div className="send-answer">
      <strong>{from}의 답</strong> <time>{clock.format(answer.at)}</time>
      {answer.state === "waiting" && <p role="status">비서가 읽고 있습니다…</p>}
      {answer.state === "failed" && (
        <p className="error" role="alert">
          비서가 읽지 못했습니다. {answer.error} <button onClick={() => run(hearAgain(answer.id))}>다시 읽기</button>
        </p>
      )}
      {answer.report && <Prose text={answer.report} />}
      <details open={answer.state === "failed"}>
        <summary>원문</summary>
        <Prose text={plainText(answer.text)} asTyped />
      </details>
    </div>
  );
}

interface Draft {
  text: string;
  files: Picked[];
  /** The ID of its first try. */
  request: string;
}

/** What was written in each conversation and not sent. */
const drafts = new Map<string | null, Draft>();

interface ComposerProps {
  place: string | null;
  problem: string;
  /** The same request twice is stored once. */
  onSend(request: string, text: string, files: { id: string; name: string }[]): Promise<void>;
}

function Composer({ place, problem, onSend }: ComposerProps) {
  const { enterSends } = useUiSettings();
  const [{ text, files }, setDraft] = useState<Draft>(drafts.get(place) ?? { text: "", files: [], request: "" });
  const [sending, setSending] = useState(false);
  const [error, setError] = useState("");
  const form = useRef<HTMLFormElement>(null);
  const input = useRef<HTMLInputElement>(null);
  const write = (change: Partial<Draft>) => {
    const draft = { text, files, ...change, request: "" };
    drafts.set(place, draft);
    setDraft(draft);
  };
  const add = (more: File[], folders = false) => {
    if (sending) return;
    const { picked, problem } = pick(files, more);
    setError([problem, folders && "폴더는 붙일 수 없습니다."].filter(Boolean).join(" "));
    write({ files: picked });
    form.current!.querySelector("textarea")!.focus();
  };
  const over = useDrop(form, add);
  const blocked = problem !== "" || sending || (text.trim() === "" && files.length === 0);

  const submit = async (event?: FormEvent) => {
    event?.preventDefault();
    if (blocked) return;
    // Kept until the text has arrived, so that a second try cannot store it twice.
    const request = drafts.get(place)?.request || crypto.randomUUID();
    drafts.set(place, { text, files, request });
    setSending(true);
    setError("");
    try {
      await onSend(request, text.trim(), await upload(files));
      files.forEach(drop);
      write({ text: "", files: [] });
    } catch (cause) {
      setError(`보내지 못했습니다. ${cause}`);
    } finally {
      setSending(false);
    }
  };
  const onKeyDown = (event: KeyboardEvent) => {
    // WebKit ends a composition before the Enter that ended it, and marks that key as 229.
    if (event.nativeEvent.isComposing || event.keyCode === 229 || !sendsNow(event, enterSends)) return;
    event.preventDefault();
    void submit();
  };
  const onPaste = (event: ClipboardEvent) => {
    const copied = pasted(event.clipboardData);
    if (copied.length === 0) return;
    event.preventDefault();
    add(copied);
  };
  return (
    <form ref={form} className="composer" onSubmit={submit}>
      <div data-over={over || undefined}>
        <PickedFiles
          files={files}
          disabled={sending}
          onRemove={(one) => {
            drop(one);
            write({ files: files.filter((file) => file !== one) });
          }}
        />
        <input
          ref={input}
          type="file"
          multiple
          hidden
          onChange={(event) => {
            add([...event.target.files!]);
            // So that the same file can be picked again after it was taken out.
            event.target.value = "";
          }}
        />
        <button
          type="button"
          className="quiet"
          aria-label="파일 붙이기"
          title="이미지나 파일 붙이기. 대화에 끌어 놓거나 붙여넣어도 됩니다"
          disabled={sending}
          onClick={() => input.current!.click()}
        >
          <AttachIcon />
        </button>
        <textarea
          aria-label="비서에게 보낼 말"
          placeholder={over ? "여기에 놓으면 붙입니다" : problem ? "비서가 연결되면 보낼 수 있습니다" : "비서에게 할 일을 적어 주세요"}
          rows={2}
          value={text}
          readOnly={sending}
          onChange={(event) => write({ text: event.target.value })}
          onKeyDown={onKeyDown}
          onPaste={onPaste}
        />
        <button aria-label="보내기" title={problem || `보내기 (${enterSends ? "Enter" : "⌘Enter"})`} disabled={blocked}>
          <SendIcon />
        </button>
      </div>
      {error && <p className="error" role="alert">{error}</p>}
    </form>
  );
}
