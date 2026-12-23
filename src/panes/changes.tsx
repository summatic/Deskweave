import { invoke } from "@tauri-apps/api/core";
import { useEffect, useState } from "react";
import { ChangedFiles, Counts, type FileChange, usePolled } from "../changes/ChangedFiles.tsx";
import { definePane, type PaneProps } from "../pane.ts";

/** What the files are compared with. The core offers those that a project has. */
type Since = "commit" | "branch" | "job";

interface Changes {
  folder: string;
  branch: string | null;
  since: Since;
  choices: Since[];
  files: FileChange[];
  truncated: boolean;
}

/** To show a project from another pane, call `open("changes", { folder })` with its absolute path. */
export interface ChangesParams {
  folder: string;
  since: Since;
  file: string;
}

const SINCE_NAMES: Record<Since, string> = {
  commit: "커밋하지 않은 변경",
  branch: "커밋한 변경까지",
  job: "맡긴 작업이 바꾼 전체",
};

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
        <ChangedFiles
          key={changes.folder}
          files={files}
          truncated={changes.truncated}
          current={current}
          patchKey={changes.since}
          visible={visible}
          onSelect={(file) => setParams({ file })}
          readPatch={({ path, old_path }) =>
            invoke("file_patch", { folder: changes.folder, since: changes.since, path, oldPath: old_path })
          }
        />
      )}
    </div>
  );
}

export default definePane<ChangesParams>({ title: "변경 내용", key: "folder", component: ChangesPane });
