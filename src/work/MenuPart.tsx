import { type ReactNode, useState } from "react";

interface MenuPartProps {
  title: string;
  /** Shown beside the title while the part is folded. */
  news?: string;
  /** Whether it is folded until the user opens it. */
  folded?: boolean;
  /** Buttons at the right of the title. */
  actions?: ReactNode;
  children: ReactNode;
}

/** A part of the left menu under the work list. It stays folded or open as the user left it. */
export function MenuPart({ title, news, folded = false, actions, children }: MenuPartProps) {
  const key = `menu-part:${title}`;
  const [open, setOpen] = useState((localStorage.getItem(key) ?? (folded ? "folded" : "open")) === "open");
  return (
    <section className="menu-part" aria-label={title}>
      <details
        className="fold"
        open={open}
        onToggle={({ currentTarget }) => {
          setOpen(currentTarget.open);
          localStorage.setItem(key, currentTarget.open ? "open" : "folded");
        }}
      >
        <summary>
          {title}
          {!open && news && <small>{news}</small>}
        </summary>
        {children}
      </details>
      {/* Beside the summary and not in it, where a button would fold the part too. */}
      {actions && <div className="menu-part-actions">{actions}</div>}
    </section>
  );
}
