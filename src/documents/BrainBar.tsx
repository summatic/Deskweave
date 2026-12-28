import { useContext } from "react";
import { SettingsIcon } from "../icons.tsx";
import { SettingsContext } from "../settings.tsx";
import { nameOf } from "./tree.ts";
import { useSync } from "./use-sync.ts";

interface BrainBarProps {
  /** Where the window's second brain is, once it is known. */
  folder: string | undefined;
  visible: boolean;
  notify(message: string): void;
}

/** Says which folder the second brain is, and syncs it when asked. The settings choose the folder and the repository. */
export function BrainBar({ folder, visible, notify }: BrainBarProps) {
  const openSettings = useContext(SettingsContext);
  const { repository, busy, run } = useSync(visible, notify);
  return (
    <div className="bar">
      <h2 className="bar-title" title={folder?.normalize("NFC")}>
        {folder && nameOf(folder)}
      </h2>
      {repository && (
        <button className="quiet" disabled={busy} title={repository} onClick={run}>
          {busy ? "동기화 중…" : "지금 동기화"}
        </button>
      )}
      <button className="quiet" aria-label="폴더와 저장소 정하기" title="폴더와 저장소 정하기" onClick={() => openSettings("brain")}>
        <SettingsIcon />
      </button>
    </div>
  );
}
