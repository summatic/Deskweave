import { invoke } from "@tauri-apps/api/core";
import { type MouseEvent, useEffect, useMemo, useRef, useState } from "react";
import { renderMarkdown, resolveLink } from "../documents/markdown.ts";
import { CloseIcon } from "../icons.tsx";
import type { Task } from "../secretary/model.ts";
import { addNote, giveFeedback, removeNote, useChat } from "../secretary/store.ts";
import { compare, type Part } from "./compare.ts";
import { ACTION_NAMES, placeText, type Version } from "./model.ts";
import { blocksAt, type Passage, selectedPassage } from "./passage.ts";
import "../documents/documents.css";
import "./results.css";

export interface ResultParams {
  /** The one to show. The latest without it. */
  version?: number;
  /** An earlier one to compare it with. */
  base?: number;
}

interface ResultViewProps extends ResultParams {
  task: string;
  onChange(params: ResultParams): void;
  onOpen(kind: string, params: object): void;
  notify(message: string): void;
}

const time = new Intl.DateTimeFormat("ko-KR", { dateStyle: "short", timeStyle: "short" });

export function useVersions(task: string) {
  // The chat is read anew after every change of the records, so its tasks tell when to look again.
  const { tasks } = useChat();
  const [versions, setVersions] = useState<Version[]>();
  const [error, setError] = useState("");
  useEffect(() => {
    let stopped = false;
    invoke<Version[]>("task_versions", { task }).then(
      (next) => {
        if (stopped) return;
        setVersions(next);
        setError("");
      },
      (reason) => {
        if (!stopped) setError(String(reason));
      },
    );
    return () => {
      stopped = true;
    };
  }, [task, tasks]);
  return { versions, error, task: tasks.find(({ id }) => id === task) };
}

/** The result of a task: its versions, what the user said about each, and what changed between two. */
export function ResultView({ task: id, version, base, onChange, onOpen, notify }: ResultViewProps) {
  const { versions, error, task } = useVersions(id);
  if (error) {
    return (
      <p role="alert" className="result-message error">
        {error}
      </p>
    );
  }
  if (!versions) return null;
  const latest = versions.at(-1);
  if (!latest) return <p className="result-message">아직 결과가 없습니다.</p>;
  const shown = versions.find(({ number }) => number === version) ?? latest;
  const earlier = versions.filter(({ number }) => number < shown.number);
  const compared = earlier.find(({ number }) => number === base);
  const show = (next: Version) => onChange({ version: next === latest ? undefined : next.number, base: undefined });

  return (
    <div className="result">
      <header className="bar">
        <h2 className="bar-title" title={shown.title}>
          {shown.title}
        </h2>
        {versions.length > 1 && (
          <>
            <select
              aria-label="버전"
              value={shown.number}
              onChange={(event) => show(versions.find(({ number }) => number === Number(event.target.value))!)}
            >
              {[...versions].reverse().map((each) => (
                <option key={each.number} value={each.number}>
                  v{each.number}
                  {each === latest && " (최신)"}
                </option>
              ))}
            </select>
            {earlier.length > 0 && (
              <select
                aria-label="비교할 버전"
                value={compared?.number ?? ""}
                onChange={(event) => onChange({ version, base: Number(event.target.value) || undefined })}
              >
                <option value="">비교 안 함</option>
                {[...earlier].reverse().map(({ number }) => (
                  <option key={number} value={number}>
                    v{number}과 비교
                  </option>
                ))}
              </select>
            )}
          </>
        )}
        {task?.state === "running" && <span className="muted">새 버전을 만들고 있습니다</span>}
      </header>
      <Body
        key={shown.number}
        task={id}
        name={task?.title}
        state={task?.state}
        version={shown}
        before={earlier.at(-1)}
        compared={compared}
        onOpen={onOpen}
        notify={notify}
      />
    </div>
  );
}

interface BodyProps {
  task: string;
  name?: string;
  state?: Task["state"];
  version: Version;
  /** The version whose comments this one answers. */
  before?: Version;
  compared?: Version;
  onOpen: ResultViewProps["onOpen"];
  notify: ResultViewProps["notify"];
}

function Body({ task, name, state, version, before, compared, onOpen, notify }: BodyProps) {
  const article = useRef<HTMLElement>(null);
  const [picked, setPicked] = useState<Passage | null>(null);
  const [text, setText] = useState("");
  const [busy, setBusy] = useState(false);
  const { path, notes, open } = version;
  const html = useMemo(
    () => renderMarkdown("artifacts", path, version.text, { lines: true }),
    [path, version.text],
  );
  /** React must not write the text anew on other changes, because that would end the user's selection. */
  const content = useMemo(() => ({ __html: html }), [html]);

  useEffect(() => {
    const element = article.current;
    if (!element) return;
    const marked = [
      ...notes.flatMap((note, index) => blocksAt(element, note).map((block) => ["data-note", String(index + 1), block] as const)),
      ...(picked ? blocksAt(element, picked).map((block) => ["data-picked", "", block] as const) : []),
    ];
    marked.forEach(([name, value, block]) => block.setAttribute(name, value));
    return () => marked.forEach(([name, , block]) => block.removeAttribute(name));
  }, [notes, picked, html, compared]);

  const pick = () => {
    if (!open || !article.current) return;
    const next = selectedPassage(article.current);
    // A click somewhere else must not lose a comment that is being written.
    if (next || text.trim() === "") setPicked(next);
  };
  const openLink = (event: MouseEvent) => {
    const link = (event.target as Element).closest("a");
    if (!link) return;
    // Following it would replace the whole app with that page.
    event.preventDefault();
    const target = resolveLink("artifacts", path, link.getAttribute("href") ?? "");
    if (target?.kind === "external") invoke("open_link", { url: target.url }).catch((reason) => notify(String(reason)));
    else if (target) onOpen("artifacts", { path: target.path });
  };
  const act = async (action: () => Promise<void>) => {
    setBusy(true);
    try {
      await action();
      return true;
    } catch (reason) {
      notify(String(reason));
      return false;
    } finally {
      setBusy(false);
    }
  };
  const save = async () => {
    if (!picked || !(await act(() => addNote(task, version.number, { ...picked, text: text.trim() })))) return;
    setPicked(null);
    setText("");
  };

  return (
    <div className="result-body documents">
      <div className="result-text">
        {compared ? (
          <Comparison before={compared} after={version} />
        ) : (
          <article
            ref={article}
            onMouseUp={pick}
            onKeyUp={pick}
            onClick={openLink}
            onAuxClick={openLink}
            dangerouslySetInnerHTML={content}
          />
        )}
      </div>
      <aside aria-label="코멘트">
        {before && version.addressed.length > 0 && (
          <section>
            <h3>v{before.number} 코멘트 반영</h3>
            <ul>
              {version.addressed.map(({ number, done, how }) => (
                <li key={number} className="card">
                  <span className="result-done" data-done={done}>
                    {done ? "반영함" : "반영 안 함"}
                  </span>
                  <p>{before.notes[number - 1]?.text}</p>
                  <p className="muted">{how}</p>
                </li>
              ))}
            </ul>
          </section>
        )}
        <section>
          <h3>코멘트 {notes.length > 0 && notes.length}</h3>
          <ul>
            {notes.map((note, index) => (
              <li key={note.id} className="card">
                <button
                  className="quiet result-passage"
                  title={note.code ? "코드에서 보기" : "글에서 보기"}
                  // The code is there as it is now, without the earlier versions.
                  disabled={note.code ? !open : !!compared}
                  onClick={() => {
                    if (note.code) onOpen("task-changes", { task, title: name, file: note.code.path });
                    else blocksAt(article.current!, note)[0]?.scrollIntoView({ block: "center" });
                  }}
                >
                  <span className="result-number">{index + 1}</span> {note.code ? placeText(note.code) : note.passage}
                </button>
                <p>{note.text}</p>
                {open && (
                  <button
                    className="quiet result-remove"
                    aria-label={`코멘트 ${index + 1} 지우기`}
                    title="지우기"
                    disabled={busy}
                    onClick={() => act(() => removeNote(task, version.number, note.id))}
                  >
                    <CloseIcon />
                  </button>
                )}
              </li>
            ))}
          </ul>
          {!open && notes.length === 0 && <p className="muted">이 버전에 단 코멘트가 없습니다.</p>}
          {open && !picked && (
            <p className="muted">
              {compared ? "비교를 끄면 코멘트를 달 수 있습니다." : "글에서 부분을 끌어서 고르면 코멘트를 달 수 있습니다."}
            </p>
          )}
          {open && picked && (
            <form
              onSubmit={(event) => {
                event.preventDefault();
                void save();
              }}
            >
              <blockquote>{picked.passage}</blockquote>
              <textarea
                aria-label="고른 부분에 코멘트"
                placeholder="이 부분을 어떻게 할까요?"
                rows={3}
                value={text}
                onChange={(event) => setText(event.target.value)}
              />
              <div>
                <button className="primary" disabled={busy || text.trim() === ""}>
                  코멘트 달기
                </button>
                <button
                  type="button"
                  onClick={() => {
                    setPicked(null);
                    setText("");
                  }}
                >
                  취소
                </button>
              </div>
            </form>
          )}
          {open && notes.length > 0 && state === "feedback" && (
            <p className="muted">오른쪽 피드백에서 수정 지시를 누르면 코멘트가 함께 전달됩니다.</p>
          )}
          {open && notes.length > 0 && state !== "feedback" && (
            <button className="primary" disabled={busy} onClick={() => act(() => giveFeedback(task, "revise", ""))}>
              코멘트대로 수정 지시
            </button>
          )}
        </section>
        {version.remark && (
          <section>
            <h3>내 결정</h3>
            <p>
              <strong>{ACTION_NAMES[version.remark.action]}</strong>{" "}
              <span className="muted">{time.format(version.remark.at)}</span>
            </p>
            {version.remark.comment && <p>{version.remark.comment}</p>}
          </section>
        )}
      </aside>
    </div>
  );
}

/** Lines around a change that stay in view. */
const AROUND = 2;

function Comparison({ before, after }: { before: Version; after: Version }) {
  const blocks = useMemo(() => compare(before.text, after.text), [before.text, after.text]);
  if (blocks.every(({ kind }) => kind === "same")) {
    return <p className="result-message">v{before.number}과 내용이 같습니다.</p>;
  }
  return (
    <div className="comparison" aria-label={`v${before.number}과 v${after.number} 비교`}>
      {blocks.map((block, index) => {
        if (block.kind !== "same") return <Line key={index} kind={block.kind} parts={block.parts} />;
        const { lines } = block;
        const head = index === 0 ? 0 : AROUND;
        const tail = index === blocks.length - 1 ? 0 : AROUND;
        const plain = (some: string[]) => some.map((text, at) => <Line key={at} kind="same" parts={[{ text, changed: false }]} />);
        if (lines.length <= head + tail + 1) return <div key={index}>{plain(lines)}</div>;
        return (
          <div key={index}>
            {plain(lines.slice(0, head))}
            <details>
              <summary>같은 내용 {lines.length - head - tail}줄</summary>
              {plain(lines.slice(head, lines.length - tail))}
            </details>
            {plain(lines.slice(lines.length - tail))}
          </div>
        );
      })}
    </div>
  );
}

const SIGNS = { same: "", removed: "−", added: "+" };

function Line({ kind, parts }: { kind: keyof typeof SIGNS; parts: Part[] }) {
  // A line that is new as a whole needs no marks inside.
  const marks = parts.some(({ changed }) => !changed);
  return (
    <div className="comparison-line" data-kind={kind}>
      <span>{SIGNS[kind]}</span>
      <p>{parts.map(({ text, changed }, at) => (changed && marks ? <mark key={at}>{text}</mark> : text))}</p>
    </div>
  );
}
