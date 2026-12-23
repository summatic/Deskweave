import { type ReactNode, useEffect, useState } from "react";

interface PopoverProps {
  /** What the button shows. */
  label: ReactNode;
  /** The button's name when it shows only an icon. */
  title?: string;
  onOpen?(): void;
  children(close: () => void): ReactNode;
}

/** A button that opens a menu next to itself. */
export function Popover({ label, title, onOpen, children }: PopoverProps) {
  const [open, setOpen] = useState(false);
  const close = () => setOpen(false);

  useEffect(() => {
    if (!open) return;
    const onKey = (event: KeyboardEvent) => {
      if (event.key !== "Escape") return;
      // Otherwise the terminal would get it too.
      event.preventDefault();
      event.stopPropagation();
      close();
    };
    window.addEventListener("keydown", onKey, true);
    return () => window.removeEventListener("keydown", onKey, true);
  }, [open]);

  return (
    <div className="popover">
      <button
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
