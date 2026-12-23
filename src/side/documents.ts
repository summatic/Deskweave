import type { Task } from "../secretary/model.ts";
import { isReportOf } from "../work/items.ts";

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
}

const plain = (text: string) => text.normalize("NFC").toLowerCase();
const newestFirst = (a: DocumentRow, b: DocumentRow) => b.at - a.at;

export function documentRow({ path, modified_ms }: DocumentFile): DocumentRow {
  const parts = path.normalize("NFC").split("/");
  return { path, title: parts.pop()!, detail: parts.join("/"), at: modified_ms };
}

/** Results of leads, each once and under its own title, and the other files that agents made. */
export function artifactRows(tasks: Task[], files: DocumentFile[]): DocumentRow[] {
  const results = tasks.flatMap(({ title, updated, result }) =>
    result ? [{ path: result.artifact.path, title: result.artifact.title, detail: title, at: updated }] : [],
  );
  const listed = new Set(results.map(({ path }) => path));
  const others = files.filter(({ path }) => !listed.has(path) && !isReportOf(tasks, path)).map(documentRow);
  return [...results, ...others].sort(newestFirst);
}

export const brainRows = (files: DocumentFile[]) => files.map(documentRow).sort(newestFirst);

export function findRows(rows: DocumentRow[], search: string): DocumentRow[] {
  const wanted = plain(search.trim());
  return rows.filter(({ path, title, detail }) => plain(`${path} ${title} ${detail}`).includes(wanted));
}
