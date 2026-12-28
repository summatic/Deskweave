import { useContext } from "react";
import { SettingsContext } from "../settings.tsx";
import { useSync } from "./use-sync.ts";

interface SyncPanelProps {
  visible: boolean;
  notify(message: string): void;
}

/** Syncs the window's second brain when asked. The settings choose its folder and repository. */
export function SyncPanel({ visible, notify }: SyncPanelProps) {
  const openSettings = useContext(SettingsContext);
  const { repository, busy, run } = useSync(visible, notify);
  return (
    <div className="documents-sync">
      {repository && (
        <>
          <p>{repository}</p>
          <button disabled={busy} onClick={run}>
            {busy ? "동기화 중…" : "지금 동기화"}
          </button>
        </>
      )}
      <button className="quiet" onClick={() => openSettings("brain")}>
        폴더와 저장소 정하기
      </button>
    </div>
  );
}
