import { memo, type ReactNode, useEffect, useMemo, useRef, useState } from "react";
import { ChevronIcon, UpIcon } from "../icons.tsx";
import { parsePatch } from "./diff.ts";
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

interface ChangedFilesProps {
  files: FileChange[];
  truncated: boolean;
  current: FileChange;
  /** Changes when the same file has to be read anew, for example against something else. */
  patchKey: string;
  visible: boolean;
  onSelect(path: string): void;
  readPatch: ReadPatch;
}

/** The changed files, and what changed in one of them. */
export function ChangedFiles({ files, truncated, current, patchKey, visible, onSelect, readPatch }: ChangedFilesProps) {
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
                {file.lines && <Counts lines={file.lines} />}
                <small>{[STATUS_NAMES[file.status] ?? file.status, file.path.slice(0, Math.max(0, file.path.lastIndexOf("/")))].filter(Boolean).join(" · ")}</small>
              </button>
            </li>
          ))}
        </ul>
        {truncated && <p>바뀐 파일이 너무 많아 일부만 보여 줍니다.</p>}
      </nav>
      <FileView key={current.path} file={current} patchKey={patchKey} visible={visible} readPatch={readPatch}>
        {files.length > 1 && <Steps files={files} current={current} onSelect={onSelect} />}
      </FileView>
    </div>
  );
}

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

interface FileViewProps extends Pick<ChangedFilesProps, "patchKey" | "visible" | "readPatch"> {
  file: FileChange;
  /** Stands at the end of the line with the file's name. */
  children: ReactNode;
}

function FileView({ file, patchKey, visible, readPatch, children }: FileViewProps) {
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
        {patch && <Rows patch={patch.text} emptyText={emptyText(file)} />}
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

const Rows = memo(function Rows({ patch, emptyText }: { patch: string; emptyText: string }) {
  const rows = useMemo(() => parsePatch(patch), [patch]);
  if (rows.length === 0) return <p className="changes-message">{emptyText}</p>;
  return (
    <table className="changes-rows">
      <tbody>
        {rows.map((row, at) => (
          <tr key={at} data-kind={row.kind}>
            <td>{row.old}</td>
            <td>{row.new}</td>
            <td>{SIGNS[row.kind]}</td>
            <td>{row.text}</td>
          </tr>
        ))}
      </tbody>
    </table>
  );
});
