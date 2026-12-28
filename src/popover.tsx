import { type ReactNode, useEffect, useLayoutEffect, useRef, useState } from "react";
import { MoreIcon } from "./icons.tsx";

interface PopoverProps {
  /** What the button shows. */
  label: ReactNode;
  /** The button's name when it shows only an icon. */
  title?: string;
  /** With the frame of a button that stands by itself. */
  framed?: boolean;
  onOpen?(): void;
  children(close: () => void): ReactNode;
}

/** Between a menu and the edge of the window. */
const MARGIN = 8;

/** Calls `close` on Escape while `open`, before anything else in the window gets the key. */
export function useEscape(open: boolean, close: () => void): void {
  const latest = useRef(close);
  latest.current = close;
  useEffect(() => {
    if (!open) return;
    const onKey = (event: KeyboardEvent) => {
      if (event.key !== "Escape") return;
      // Otherwise the terminal would get it too.
      event.preventDefault();
      event.stopPropagation();
      latest.current();
    };
    window.addEventListener("keydown", onKey, true);
    return () => window.removeEventListener("keydown", onKey, true);
  }, [open]);
}

export interface Point {
  x: number;
  y: number;
}

/** Just under a button. */
export function below(button: Element): Point {
  const { left, bottom } = button.getBoundingClientRect();
  return { x: left, y: bottom + 2 };
}

/** A menu at a point of the window, moved as far as it takes to be seen whole. */
export function ContextMenu({ at, onClose, children }: { at: Point; onClose(): void; children: ReactNode }) {
  const menu = useRef<HTMLDivElement>(null);
  useEscape(true, onClose);
  useLayoutEffect(() => {
    const { style, offsetWidth, offsetHeight } = menu.current!;
    style.left = `${Math.max(MARGIN, Math.min(at.x, window.innerWidth - offsetWidth - MARGIN))}px`;
    style.top = `${Math.max(MARGIN, Math.min(at.y, window.innerHeight - offsetHeight - MARGIN))}px`;
  }, [at]);
  useEffect(() => menu.current!.querySelector<HTMLElement>("button:enabled")?.focus(), []);
  return (
    <>
      <div className="menu-backdrop" onClick={onClose} onContextMenu={(event) => (event.preventDefault(), onClose())} />
      <div className="menu context-menu" ref={menu}>
        {children}
      </div>
    </>
  );
}

/** A button that opens a menu next to itself. */
export function Popover({ label, title, framed, onOpen, children }: PopoverProps) {
  const [open, setOpen] = useState(false);
  const close = () => setOpen(false);
  useEscape(open, close);

  return (
    <div className="popover">
      <button
        className={framed ? undefined : "quiet"}
        aria-expanded={open}
        aria-label={title}
        title={title}
        onClick={() => {
          setOpen(!open);
          if (!open) onOpen?.();
        }}
      >
        {label}
      </button>
      {open && (
        <>
          <div className="menu-backdrop" onClick={close} />
          <div className="menu">{children(close)}</div>
        </>
      )}
    </div>
  );
}

/** What is needed only now and then, at the end of a pane's bar or of a line. */
export function MoreMenu({ title, children }: { title: string; children: ReactNode }) {
  const [at, setAt] = useState<Point>();
  return (
    <>
      <button
        type="button"
        className="quiet"
        aria-label={title}
        title={title}
        aria-expanded={at !== undefined}
        onClick={({ currentTarget }) => setAt(below(currentTarget))}
      >
        <MoreIcon />
      </button>
      {at && (
        <ContextMenu at={at} onClose={() => setAt(undefined)}>
          {/* Whatever is chosen, the menu has done its work. */}
          <div className="menu-group" onClick={() => setAt(undefined)}>
            {children}
          </div>
        </ContextMenu>
      )}
    </>
  );
}
