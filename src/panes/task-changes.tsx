import { invoke } from "@tauri-apps/api/core";
import { useEffect } from "react";
import { ChangedFiles, type FileChange, usePolled } from "../changes/ChangedFiles.tsx";
import { definePane, type PaneProps } from "../pane.ts";

interface Params {
  task: string;
  title: string;
  file: string;
}

/** What approving a lead's result puts into the original project. */
function TaskChangesPane({ visible, params, setParams, setTitle }: PaneProps<Params>) {
  const { task, title, file } = params;
  const { answer: changes, error } = usePolled(visible && !!task, task ?? "", () =>
    invoke<{ files: FileChange[]; truncated: boolean }>("task_changes", { task }),
  );
  useEffect(() => setTitle(title ? `변경안: ${title}` : "변경안"), [title, setTitle]);

  const files = changes?.files ?? [];
  const current = files.find(({ path }) => path === file) ?? files[0];
  return (
    <div className="changes">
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
          patchKey={task!}
          visible={visible}
          onSelect={(path) => setParams({ file: path })}
          readPatch={({ path, old_path }) => invoke("task_patch", { task, path, oldPath: old_path })}
        />
      )}
    </div>
  );
}

export default definePane<Params>({ title: "변경안", key: "task", listed: false, component: TaskChangesPane });
