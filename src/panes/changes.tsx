import { invoke } from "@tauri-apps/api/core";
import { memo, useEffect, useMemo, useRef, useState } from "react";
import { parsePatch } from "../changes/diff.ts";
import { definePane, type PaneProps } from "../pane.ts";
import "./changes.css";

/** What the files are compared with. The core offers those that a project has. */
type Since = "commit" | "branch" | "job";

interface FileChange {
  path: string;
  old_path: string | null;
  status: string;
  lines: { added: number; removed: number } | null;
}

interface Changes {
  folder: string;
  branch: string | null;
  since: Since;
  choices: Since[];
  files: FileChange[];
  truncated: boolean;
}

interface PatchText {
  text: string;
  truncated: boolean;
}

/** To show a project from another pane, call `open("changes", { folder })` with its absolute path. */
export interface ChangesParams {
  folder: string;
  since: Since;
  file: string;
}

const REFRESH_MS = 3000;

const SINCE_NAMES: Record<Since, string> = {
  commit: "커밋하지 않은 변경",
  branch: "커밋한 변경까지",
  job: "맡긴 작업이 바꾼 전체",
};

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
function usePolled<T>(active: boolean, key: string, ask: () => Promise<T>) {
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

function useProjects(visible: boolean, notify: (message: string) => void): string[] | undefined {
  const [projects, setProjects] = useState<string[]>();
  useEffect(() => {
    if (!visible) return;
    invoke<string[]>("list_projects").then(setProjects, (reason) => notify(String(reason)));
  }, [visible, notify]);
  return projects;
}

function ChangesPane({ space, visible, params, setParams, setTitle, notify }: PaneProps<ChangesParams>) {
  const projects = useProjects(visible, notify);
  const folder = params.folder ?? (projects?.length === 1 ? projects[0] : undefined);
  const { answer: changes, error } = usePolled(
    visible && !!folder,
    JSON.stringify([folder, params.since]),
    () => invoke<Changes>("project_changes", { folder, since: params.since }),
  );
  const files = changes?.files ?? [];
  const current = files.find((file) => file.path === params.file) ?? files[0];
  const top = changes?.folder ?? folder;

  // Remembers the file shown first, so that a newly changed one does not take its place while it is read.
  const first = params.file ? undefined : current?.path;
  useEffect(() => {
    if (first) setParams({ file: first });
  }, [first, setParams]);

  const nameOf = (path: string) => {
    if (path.startsWith(`${space.root}/evoroute/`)) return "맡긴 작업의 복제본";
    return path.startsWith(`${space.root}/`) ? path.slice(space.root.length + 1) : path;
  };
  const name = top && nameOf(top).split("/").at(-1);
  useEffect(() => setTitle(name ? `변경: ${name}` : "변경 내용"), [name, setTitle]);

  const options = [...new Set([...(top ? [top] : []), ...(projects ?? [])])].sort();
  const total = files.reduce(
    (sum, { lines }) => ({ added: sum.added + (lines?.added ?? 0), removed: sum.removed + (lines?.removed ?? 0) }),
    { added: 0, removed: 0 },
  );

  return (
    <div className="changes">
      <header>
        <select
          aria-label="프로젝트"
          value={top ?? ""}
          onChange={(event) => setParams({ folder: event.target.value, since: undefined, file: undefined })}
        >
          {!top && <option value="">프로젝트 고르기</option>}
          {options.map((path) => (
            <option key={path} value={path}>
              {nameOf(path)}
            </option>
          ))}
        </select>
        {changes && changes.choices.length > 1 && (
          <select
            aria-label="보여 줄 변경"
            value={changes.since}
            onChange={(event) => setParams({ since: event.target.value as Since })}
          >
            {changes.choices.map((since) => (
              <option key={since} value={since}>
                {SINCE_NAMES[since]}
              </option>
            ))}
          </select>
        )}
        {changes && (
          <span className="changes-summary">
            {changes.branch && <span className="changes-branch">{changes.branch}</span>}
            {files.length > 0 && (
              <>
                파일 {files.length}
                {changes.truncated && "+"}개 <Counts lines={total} />
              </>
            )}
          </span>
        )}
      </header>
      {error && (
        <p role="alert" className="changes-message">
          {error}
        </p>
      )}
      {!folder && projects && (
        <p className="changes-message">
          {projects.length > 0
            ? "변경 내용을 볼 프로젝트를 고르세요."
            : `Git 저장소가 없습니다. 프로젝트를 ${space.root} 안에 두면 여기에 나타납니다.`}
        </p>
      )}
      {folder && !changes && !error && <p className="changes-message">불러오는 중…</p>}
      {changes && files.length === 0 && (
        <p className="changes-message">
          {changes.since === "commit" ? "마지막 커밋 뒤로 바뀐 파일이 없습니다." : "바뀐 파일이 없습니다."}
          {changes.since === "commit" && changes.choices.includes("branch") && (
            <button onClick={() => setParams({ since: "branch" })}>커밋한 변경까지 보기</button>
          )}
        </p>
      )}
      {changes && current && (
        <div className="changes-body">
          <nav aria-label="바뀐 파일">
            <ul>
              {files.map((file) => (
                <li key={file.path}>
                  <button
                    aria-current={file === current}
                    title={file.old_path ? `${file.old_path} → ${file.path}` : file.path}
                    onClick={() => setParams({ file: file.path })}
                  >
                    <FileName path={file.path} />
                    <span className="changes-meta">
                      {STATUS_NAMES[file.status] ?? file.status} {file.lines && <Counts lines={file.lines} />}
                    </span>
                  </button>
                </li>
              ))}
            </ul>
            {changes.truncated && <p>바뀐 파일이 너무 많아 일부만 보여 줍니다.</p>}
          </nav>
          <FileView
            key={`${changes.folder}\n${current.path}`}
            folder={changes.folder}
            since={changes.since}
            file={current}
            visible={visible}
          />
        </div>
      )}
    </div>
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

function Counts({ lines }: { lines: { added: number; removed: number } }) {
  return (
    <span className="changes-counts">
      <span data-kind="added">+{lines.added}</span> <span data-kind="removed">−{lines.removed}</span>
    </span>
  );
}

interface FileViewProps {
  folder: string;
  since: Since;
  file: FileChange;
  visible: boolean;
}

function FileView({ folder, since, file, visible }: FileViewProps) {
  const { answer: patch, error } = usePolled(visible, JSON.stringify([since, file.old_path]), () =>
    invoke<PatchText>("file_patch", { folder, since, path: file.path, oldPath: file.old_path }),
  );
  return (
    <section aria-label={file.path}>
      <div className="changes-file">
        <FileName path={file.path} />
        {file.old_path && <span className="changes-meta">이전 이름: {file.old_path}</span>}
      </div>
      <div className="changes-scroll">
        {error && (
          <p role="alert" className="changes-message">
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

export default definePane<ChangesParams>({ title: "변경 내용", key: "folder", component: ChangesPane });
