import { invoke } from "@tauri-apps/api/core";
import { useEffect, useMemo, useState } from "react";
import { ChangedFiles, type FileChange, type Review, usePolled } from "../changes/ChangedFiles.tsx";
import { definePane, type PaneProps } from "../pane.ts";
import { useVersions } from "../results/ResultView.tsx";
import { addNote, giveFeedback, removeNote } from "../secretary/store.ts";

interface Params {
  task: string;
  title: string;
  file: string;
}

/** What approving a lead's result puts into the original project. */
function TaskChangesPane({ visible, params, setParams, setTitle, notify }: PaneProps<Params>) {
  const { task, title, file } = params;
  const { answer: changes, error } = usePolled(visible && !!task, task ?? "", () =>
    invoke<{ files: FileChange[]; truncated: boolean }>("task_changes", { task }),
  );
  const version = useVersions(task ?? "").versions?.at(-1);
  const [sending, setSending] = useState(false);
  const review = useMemo((): Review | undefined => {
    if (!task || !version) return;
    const { number, notes, open } = version;
    const act = (action: Promise<void>) =>
      action.then(
        () => true,
        (reason) => {
          notify(String(reason));
          return false;
        },
      );
    return {
      notes,
      open,
      add: (note) => act(addNote(task, number, note)),
      remove: (note) => act(removeNote(task, number, note)),
    };
  }, [task, version, notify]);
  const revise = async () => {
    setSending(true);
    await giveFeedback(task!, "revise", "").catch((reason) => notify(String(reason)));
    setSending(false);
  };
  useEffect(() => setTitle(title ? `변경안: ${title}` : "변경안"), [title, setTitle]);

  const files = changes?.files ?? [];
  const current = files.find(({ path }) => path === file) ?? files[0];
  return (
    <div className="changes">
      {review?.open && files.length > 0 && (
        <header className="bar">
          <span className="changes-summary">
            {review.notes.length > 0 ? `코멘트 ${review.notes.length}개` : "줄 번호 옆을 누르면 그 줄에 코멘트를 답니다"}
          </span>
          {review.notes.length > 0 && (
            <button className="primary" disabled={sending} title="결과와 코드에 단 코멘트대로 다시 합니다" onClick={revise}>
              코멘트대로 수정 지시
            </button>
          )}
        </header>
      )}
      {error && (
        <p role="alert" className="changes-message error">
          {error}
        </p>
      )}
      {changes && files.length === 0 && <p className="changes-message">바뀐 파일이 없습니다.</p>}
      {changes && current && (
        <ChangedFiles
          files={files}
          truncated={changes.truncated}
          current={current}
          // A new version changes the same files again.
          patchKey={`${task} ${version?.number}`}
          visible={visible}
          onSelect={(path) => setParams({ file: path })}
          readPatch={({ path, old_path }) => invoke("task_patch", { task, path, oldPath: old_path })}
          review={review}
        />
      )}
    </div>
  );
}

export default definePane<Params>({ title: "변경안", key: "task", listed: false, component: TaskChangesPane });
