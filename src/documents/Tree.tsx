import type { ReactNode } from "react";
import { DocumentIcon, FolderIcon } from "../icons.tsx";
import { type Entry, type Folder, nameOf } from "./tree.ts";

interface TreeProps {
  folder: Folder;
  /** The paths of the folders that are unfolded. */
  unfolded: string[];
  onFold(path: string): void;
  /** Draws the row of a document. */
  row(entry: Entry): ReactNode;
}

/** What is in a folder: the folders in it, which unfold in place, and its documents. */
export function Tree({ folder, unfolded, onFold, row }: TreeProps) {
  return (
    <ul>
      {folder.folders.map((inner) => {
        const open = unfolded.includes(inner.path);
        return (
          <li key={inner.path}>
            <details className="fold" open={open}>
              <summary
                title={inner.path.normalize("NFC")}
                onClick={(event) => {
                  // The browser would unfold it by itself, and the pane would not know.
                  event.preventDefault();
                  onFold(inner.path);
                }}
              >
                <FolderIcon />
                <span className="tree-name">{nameOf(inner.path)}</span>
                <small>{inner.count}</small>
              </summary>
              {open && inner.folders.length + inner.documents.length === 0 && <p className="muted">Markdown 문서가 없습니다.</p>}
              {open && <Tree folder={inner} unfolded={unfolded} onFold={onFold} row={row} />}
            </details>
          </li>
        );
      })}
      {folder.documents.map((entry) => (
        <li key={entry.path}>{row(entry)}</li>
      ))}
    </ul>
  );
}

/** The icon and the name of a document in the tree. */
export function TreeName({ path }: { path: string }) {
  return (
    <span className="tree-document">
      <DocumentIcon />
      <span className="tree-name">{nameOf(path).replace(/\.(md|markdown)$/i, "")}</span>
    </span>
  );
}
