import { latestResults, taskOfFile } from "../results/model.ts";
import type { Task } from "../secretary/model.ts";

export interface DocumentFile {
  path: string;
  modified_ms: number;
}

export interface DocumentRow {
  path: string;
  title: string;
  /** The folder, or the task that made it. */
  detail: string;
  at: number;
  /** Set on a lead's result, which is opened with its versions and comments. */
  task?: string;
}

const plain = (text: string) => text.normalize("NFC").toLowerCase();
const newestFirst = (a: DocumentRow, b: DocumentRow) => b.at - a.at;

export function documentRow({ path, modified_ms }: DocumentFile): DocumentRow {
  const parts = path.normalize("NFC").split("/");
  return { path, title: parts.pop()!, detail: parts.join("/"), at: modified_ms };
}

/** Results of leads, each once and under its own title, and the other files that agents made. */
export function artifactRows(tasks: Task[], files: DocumentFile[]): DocumentRow[] {
  const results = tasks.flatMap(({ id, title, updated, result }) =>
    result ? [{ path: result.artifact.path, title: result.artifact.title, detail: title, at: updated, task: id }] : [],
  );
  const listed = new Set(results.map(({ task }) => task));
  const others = latestResults(files, tasks).flatMap((file) => {
    const task = taskOfFile(tasks, file.path);
    if (!task) return [documentRow(file)];
    // While the lead works on the next version, the last one stays.
    return listed.has(task.id) ? [] : [{ ...documentRow(file), detail: task.title, task: task.id }];
  });
  return [...results, ...others].sort(newestFirst);
}

export const brainRows = (files: DocumentFile[]) => files.map(documentRow).sort(newestFirst);

export function findRows(rows: DocumentRow[], search: string): DocumentRow[] {
  const wanted = plain(search.trim());
  return rows.filter(({ path, title, detail }) => plain(`${path} ${title} ${detail}`).includes(wanted));
}
