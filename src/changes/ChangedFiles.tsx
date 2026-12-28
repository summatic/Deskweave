import { Fragment, memo, type ReactNode, useEffect, useMemo, useRef, useState } from "react";
import { ChevronIcon, CloseIcon, UpIcon } from "../icons.tsx";
import type { NewNote, Note } from "../results/model.ts";
import { lastRowOf, linesOf, parsePatch } from "./diff.ts";
import "../panes/changes.css";

export interface FileChange {
  path: string;
  old_path: string | null;
  status: string;
  lines: { added: number; removed: number } | null;
}

interface PatchText {
  text: string;
  truncated: boolean;
}

const REFRESH_MS = 3000;

const STATUS_NAMES: Record<string, string> = {
  A: "추가",
  D: "삭제",
  M: "수정",
  R: "이름 변경",
  T: "종류 변경",
  U: "충돌",
};

/**
 * Asks the core now and then every few seconds while `active`, one call at a time. A new `key` drops
 * the old answer. An answer equal to the last one does not render again.
 */
export function usePolled<T>(active: boolean, key: string, ask: () => Promise<T>) {
  const [state, setState] = useState<{ key: string; answer?: T; error: string }>({ key, error: "" });
  const latest = useRef(ask);
  latest.current = ask;
  useEffect(() => {
    if (!active) return;
    let stopped = false;
    let timer = 0;
    let previous = "";
    const refresh = async () => {
      let next: { key: string; answer?: T; error: string };
      try {
        next = { key, answer: await latest.current(), error: "" };
      } catch (reason) {
        next = { key, error: String(reason) };
      }
      if (stopped) return;
      const text = JSON.stringify(next);
      if (text !== previous) setState(next);
      previous = text;
      timer = window.setTimeout(refresh, REFRESH_MS);
    };
    void refresh();
    return () => {
      stopped = true;
      window.clearTimeout(timer);
    };
  }, [active, key]);
  return state.key === key ? state : { key, answer: undefined, error: "" };
}

/** Comments on the lines. */
export interface Review {
  notes: Note[];
  /** Whether comments can still be added and removed. */
  open: boolean;
  /** Resolves to whether that worked. */
  add(note: NewNote): Promise<boolean>;
  remove(note: string): Promise<boolean>;
}

interface ChangedFilesProps {
  files: FileChange[];
  truncated: boolean;
  current: FileChange;
  /** Changes when the same file has to be read anew, for example against something else. */
  patchKey: string;
  visible: boolean;
  onSelect(path: string): void;
  readPatch: ReadPatch;
  /** Missing where nobody reads comments. */
  review?: Review;
}

/** The changed files, and what changed in one of them. */
export function ChangedFiles({ files, truncated, current, patchKey, visible, onSelect, readPatch, review }: ChangedFilesProps) {
  return (
    <div className="changes-body">
      <nav aria-label="바뀐 파일">
        <ul>
          {files.map((file) => (
            <li key={file.path}>
              <button
                className="quiet row"
                aria-current={file === current}
                title={file.old_path ? `${file.old_path} → ${file.path}` : file.path}
                onClick={() => onSelect(file.path)}
              >
                <span className="changes-name">{file.path.slice(file.path.lastIndexOf("/") + 1)}</span>
                <span className="changes-count">
                  {notesOn(file, review).length > 0 && <span className="tag">코멘트 {notesOn(file, review).length}</span>}
                  {file.lines && <Counts lines={file.lines} />}
                </span>
                <small>{[STATUS_NAMES[file.status] ?? file.status, file.path.slice(0, Math.max(0, file.path.lastIndexOf("/")))].filter(Boolean).join(" · ")}</small>
              </button>
            </li>
          ))}
        </ul>
        {truncated && <p>바뀐 파일이 너무 많아 일부만 보여 줍니다.</p>}
      </nav>
      <FileView key={current.path} file={current} patchKey={patchKey} visible={visible} readPatch={readPatch} review={review}>
        {files.length > 1 && <Steps files={files} current={current} onSelect={onSelect} />}
      </FileView>
    </div>
  );
}

const notesOn = ({ path }: { path: string }, review?: Review) => (review?.notes ?? []).filter(({ code }) => code?.path === path);

/** Goes through the files one after the other, as in a review. */
function Steps({ files, current, onSelect }: Pick<ChangedFilesProps, "files" | "current" | "onSelect">) {
  const at = files.indexOf(current);
  return (
    <>
      <span className="changes-meta">
        {at + 1}/{files.length}
      </span>
      <button className="quiet" aria-label="이전 파일" title="이전 파일" disabled={at === 0} onClick={() => onSelect(files[at - 1].path)}>
        <UpIcon />
      </button>
      <button className="quiet" aria-label="다음 파일" title="다음 파일" disabled={at === files.length - 1} onClick={() => onSelect(files[at + 1].path)}>
        <ChevronIcon />
      </button>
    </>
  );
}

function FileName({ path }: { path: string }) {
  const at = path.lastIndexOf("/") + 1;
  return (
    <span className="changes-name">
      <small>{path.slice(0, at)}</small>
      {path.slice(at)}
    </span>
  );
}

export function Counts({ lines }: { lines: { added: number; removed: number } }) {
  return (
    <span className="changes-counts">
      <span data-kind="added">+{lines.added}</span> <span data-kind="removed">−{lines.removed}</span>
    </span>
  );
}

type ReadPatch = (file: FileChange) => Promise<PatchText>;

interface FileViewProps extends Pick<ChangedFilesProps, "patchKey" | "visible" | "readPatch" | "review"> {
  file: FileChange;
  /** Stands at the end of the line with the file's name. */
  children: ReactNode;
}

function FileView({ file, patchKey, visible, readPatch, review, children }: FileViewProps) {
  const { answer: patch, error } = usePolled(visible, JSON.stringify([patchKey, file.old_path]), () => readPatch(file));
  return (
    <section aria-label={file.path}>
      <div className="changes-file">
        <FileName path={file.path} />
        {file.old_path && <span className="changes-meta">이전 이름: {file.old_path}</span>}
        {children}
      </div>
      <div className="changes-scroll">
        {error && (
          <p role="alert" className="changes-message error">
            {error}
          </p>
        )}
        {patch && <Rows patch={patch.text} emptyText={emptyText(file)} path={file.path} review={review} />}
        {patch?.truncated && <p className="changes-message">길어서 일부를 줄였습니다. 전체는 편집기에서 확인하세요.</p>}
      </div>
    </section>
  );
}

/** Why a changed file has no lines to show. */
function emptyText({ lines, status }: FileChange): string {
  if (!lines) return "텍스트가 아니거나 5MB보다 큰 파일이라 내용을 보여 주지 않습니다.";
  if (status === "R") return "이름만 바뀌었습니다.";
  return status === "M" ? "내용은 그대로이고 실행 권한만 바뀌었습니다." : "빈 파일입니다.";
}

const SIGNS = { added: "+", removed: "−", same: "", gap: "⋯", note: "" };

interface RowsProps {
  patch: string;
  emptyText: string;
  path: string;
  review?: Review;
}

const Rows = memo(function Rows({ patch, emptyText, path, review }: RowsProps) {
  const rows = useMemo(() => parsePatch(patch), [patch]);
  /** The first and the last row that a new comment is about. The one pressed first is `from`. */
  const [picked, setPicked] = useState<{ from: number; to: number }>();
  if (rows.length === 0) return <p className="changes-message">{emptyText}</p>;
  const first = picked && Math.min(picked.from, picked.to);
  const last = picked && Math.max(picked.from, picked.to);
  const lines = picked && linesOf(rows, first!, last!);
  const notes = notesOn({ path }, review);
  const pick = (at: number, more: boolean) =>
    setPicked((before) => {
      const next = { from: more && before ? before.from : at, to: at };
      // A comment cannot reach over lines that the patch leaves out.
      return linesOf(rows, Math.min(next.from, at), Math.max(next.from, at)) ? next : { from: at, to: at };
    });
  return (
    <table className="changes-rows">
      <tbody>
        {rows.map((row, at) => {
          const below = notes.filter(({ code }) => lastRowOf(rows, code!) === at);
          const line = row.new ?? row.old;
          return (
            <Fragment key={at}>
              <tr data-kind={row.kind} data-picked={(picked && at >= first! && at <= last!) || undefined}>
                <td>{row.old}</td>
                <td>{row.new}</td>
                <td>
                  {review?.open && line !== undefined ? (
                    <button
                      className="quiet"
                      aria-label={`${line}번째 줄에 코멘트`}
                      title="코멘트 달기. Shift를 누르고 다른 줄을 누르면 그 줄까지 고릅니다"
                      onClick={(event) => pick(at, event.shiftKey)}
                    >
                      {SIGNS[row.kind] || "·"}
                    </button>
                  ) : (
                    SIGNS[row.kind]
                  )}
                </td>
                <td>{row.text}</td>
              </tr>
              {(below.length > 0 || (lines && at === last)) && (
                <tr className="changes-notes">
                  <td colSpan={4}>
                    <div>
                      {below.map((note) => (
                        <NoteCard key={note.id} note={note} review={review!} />
                      ))}
                      {lines && at === last && (
                        <NoteForm
                          onSave={(text) => {
                            const { passage, ...place } = lines;
                            return review!.add({ passage, text, code: { path, ...place } });
                          }}
                          onClose={() => setPicked(undefined)}
                        />
                      )}
                    </div>
                  </td>
                </tr>
              )}
            </Fragment>
          );
        })}
      </tbody>
    </table>
  );
});

function NoteCard({ note, review }: { note: Note; review: Review }) {
  const [busy, setBusy] = useState(false);
  return (
    <div className="card">
      <p>{note.text}</p>
      {review.open && (
        <button
          className="quiet"
          aria-label="코멘트 지우기"
          title="지우기"
          disabled={busy}
          onClick={async () => {
            setBusy(true);
            await review.remove(note.id);
            setBusy(false);
          }}
        >
          <CloseIcon />
        </button>
      )}
    </div>
  );
}

function NoteForm({ onSave, onClose }: { onSave(text: string): Promise<boolean>; onClose(): void }) {
  const [text, setText] = useState("");
  const [busy, setBusy] = useState(false);
  return (
    <form
      onSubmit={async (event) => {
        event.preventDefault();
        setBusy(true);
        if (await onSave(text.trim())) onClose();
        else setBusy(false);
      }}
    >
      <textarea
        autoFocus
        aria-label="고른 줄에 코멘트"
        placeholder="이 줄을 어떻게 할까요?"
        rows={3}
        value={text}
        onChange={(event) => setText(event.target.value)}
      />
      <div>
        <button disabled={busy || text.trim() === ""}>코멘트 달기</button>
        <button type="button" onClick={onClose}>
          취소
        </button>
      </div>
    </form>
  );
}
