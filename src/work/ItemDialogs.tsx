import { type KeyboardEvent, useEffect, useRef, useState } from "react";
import { useEscape } from "../popover.tsx";
import { removal, type WorkItem } from "./items.ts";
import { removeWork } from "./listing.ts";

interface ItemMenuProps {
  at: { x: number; y: number };
  onRename(): void;
  onRemove(): void;
  onClose(): void;
}

/** Placed in the window and not in the list, which would cut it off. */
export function ItemMenu({ at, onRename, onRemove, onClose }: ItemMenuProps) {
  useEscape(true, onClose);
  const HEIGHT = 80;
  return (
    <>
      <div className="menu-backdrop" onClick={onClose} onContextMenu={(event) => (event.preventDefault(), onClose())} />
      <div className="menu work-item-menu" style={{ left: at.x, top: Math.min(at.y, window.innerHeight - HEIGHT) }}>
        <button autoFocus onClick={onRename}>
          이름 바꾸기
        </button>
        <button onClick={onRemove}>삭제</button>
      </div>
    </>
  );
}

/** Leaving the field keeps the name, and Escape does not. */
export function RenameField({ title, onDone }: { title: string; onDone(name: string | null): void }) {
  const [name, setName] = useState(title);
  const done = useRef(false);
  const finish = (next: string | null) => {
    // Taking the field away also takes the focus from it.
    if (done.current) return;
    done.current = true;
    onDone(next === title ? null : next);
  };
  const onKey = (event: KeyboardEvent) => {
    // WebKit ends a composition before the Enter that ended it, and marks that key as 229.
    if (event.nativeEvent.isComposing || event.keyCode === 229) return;
    if (event.key === "Enter") finish(name);
    if (event.key === "Escape") finish(null);
  };
  return (
    <input
      className="work-rename"
      aria-label="새 이름"
      placeholder="비워 두면 원래 이름"
      autoFocus
      maxLength={60}
      value={name}
      onFocus={(event) => event.target.select()}
      onChange={(event) => setName(event.target.value)}
      onKeyDown={onKey}
      onBlur={() => finish(name)}
    />
  );
}

interface RemoveDialogProps {
  item: WorkItem;
  onOpen(): void;
  onRemoved(): void;
  onClose(): void;
}

export function RemoveDialog({ item, onOpen, onRemoved, onClose }: RemoveDialogProps) {
  const dialog = useRef<HTMLDialogElement>(null);
  const [busy, setBusy] = useState(false);
  const [error, setError] = useState("");
  // The item as it was when the user asked, so that the question does not change under the click.
  const [{ text, action }] = useState(() => removal(item));
  useEffect(() => dialog.current!.showModal(), []);

  const remove = async () => {
    setBusy(true);
    try {
      await removeWork(item);
      onRemoved();
      onClose();
    } catch (cause) {
      setError(String(cause));
      setBusy(false);
    }
  };
  return (
    <dialog ref={dialog} className="close-dialog" aria-label="삭제 확인" onCancel={onClose}>
      <p>
        <strong>{item.title}</strong>
      </p>
      <p>{text}</p>
      {error && <p className="error" role="alert">{error}</p>}
      <div>
        <button autoFocus onClick={onClose}>
          취소
        </button>
        {action ? (
          <button disabled={busy} onClick={remove}>
            {action}
          </button>
        ) : (
          <button
            onClick={() => {
              onOpen();
              onClose();
            }}
          >
            작업 보기
          </button>
        )}
      </div>
    </dialog>
  );
}
