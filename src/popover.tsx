import { type ReactNode, useEffect, useRef, useState } from "react";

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
