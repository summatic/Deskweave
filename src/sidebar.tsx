import { useState } from "react";
import { PlusIcon } from "./icons.tsx";
import type { Layout } from "./layout.ts";

interface SidebarProps {
  layout: Layout;
  onSelect(id: string): void;
  onAdd(): void;
  onRename(id: string, name: string): void;
  onRemove(id: string): void;
}

export function Sidebar({ layout, onSelect, onAdd, onRename, onRemove }: SidebarProps) {
  const [renaming, setRenaming] = useState<string>();
  const [removing, setRemoving] = useState<string>();

  return (
    <nav className="sidebar" onMouseLeave={() => setRemoving(undefined)}>
      {layout.profiles.map(({ id, name }, index) =>
        renaming === id ? (
          <input
            key={id}
            defaultValue={name}
            autoFocus
            onFocus={(event) => event.target.select()}
            onBlur={(event) => {
              const next = event.target.value.trim();
              if (next) onRename(id, next);
              setRenaming(undefined);
            }}
            onKeyDown={(event) => {
              if (event.nativeEvent.isComposing) return;
              if (event.key === "Escape") event.currentTarget.value = name;
              if (event.key === "Escape" || event.key === "Enter") event.currentTarget.blur();
            }}
          />
        ) : (
          <div key={id} className={id === layout.active ? "profile active" : "profile"}>
            <button
              className="profile-name"
              title={`두 번 누르면 이름을 바꿉니다${index < 9 ? ` · ⌘${index + 1}` : ""}`}
              onClick={() => onSelect(id)}
              onDoubleClick={() => setRenaming(id)}
            >
              {name}
            </button>
            {index < 9 && <kbd>⌘{index + 1}</kbd>}
            {layout.profiles.length > 1 && (
              <button
                className="profile-remove"
                aria-label={`${name} 프로필 삭제`}
                onClick={() => (removing === id ? onRemove(id) : setRemoving(id))}
              >
                {removing === id ? "삭제" : "×"}
              </button>
            )}
          </div>
        ),
      )}
      <button className="profile-add" onClick={onAdd}>
        <PlusIcon /> 프로필
      </button>
    </nav>
  );
}
