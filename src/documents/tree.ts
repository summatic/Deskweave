export interface Entry {
  path: string;
  modified_ms: number;
}

export interface Folder {
  path: string;
  folders: Folder[];
  documents: Entry[];
  /** How many documents are in it and in the folders below it. */
  count: number;
}

/** The last part of a path. macOS can give Korean names in separate letters, which look wrong in some fonts. */
export const nameOf = (path: string) => path.slice(path.lastIndexOf("/") + 1).normalize("NFC");

/** The folders that a file is in, from the outermost to the one that holds it. */
export const foldersOf = (path: string) => [...path.matchAll(/\//g)].map(({ index }) => path.slice(0, index));

const names = new Intl.Collator("ko-KR", { numeric: true });
const byName = (a: { path: string }, b: { path: string }) => names.compare(nameOf(a.path), nameOf(b.path));

/** `folders` also names those without documents. The result is the outermost folder, whose path is empty. */
export function treeOf(folders: string[], entries: Entry[]): Folder {
  const root: Folder = { path: "", folders: [], documents: [], count: 0 };
  const known = new Map([["", root]]);
  const folderAt = (path: string): Folder => {
    const found = known.get(path);
    if (found) return found;
    const folder: Folder = { path, folders: [], documents: [], count: 0 };
    known.set(path, folder);
    folderAt(foldersOf(path).at(-1) ?? "").folders.push(folder);
    return folder;
  };
  folders.forEach(folderAt);
  for (const entry of entries) {
    const around = foldersOf(entry.path);
    folderAt(around.at(-1) ?? "").documents.push(entry);
    for (const path of ["", ...around]) folderAt(path).count += 1;
  }
  for (const folder of known.values()) {
    folder.folders.sort(byName);
    folder.documents.sort(byName);
  }
  return root;
}
