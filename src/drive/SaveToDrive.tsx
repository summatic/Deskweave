import { invoke } from "@tauri-apps/api/core";
import { useEffect, useState } from "react";
import type { DriveFile, DriveStatus } from "./model.ts";

/** Saves an artifact as a new file in Drive. Shown only while the window is connected to one. */
export function SaveToDrive({ path, visible, notify }: { path: string; visible: boolean; notify(message: string): void }) {
  const [connected, setConnected] = useState(false);
  const [busy, setBusy] = useState(false);
  useEffect(() => {
    if (!visible) return;
    invoke<DriveStatus>("drive_status").then(
      ({ account }) => setConnected(account !== null),
      () => setConnected(false),
    );
  }, [visible]);
  if (!connected) return null;

  const save = async () => {
    setBusy(true);
    try {
      const text = await invoke<string>("read_document", { source: "artifacts", path });
      // A page would lose its looks as a Google document.
      const document = !/\.html?$/i.test(path);
      const file = await invoke<DriveFile>("drive_create", { name: path.split("/").at(-1), text, document });
      notify(`내 드라이브에 ${document ? "Google 문서로 " : ""}저장했습니다: ${file.name}`);
    } catch (reason) {
      notify(String(reason));
    }
    setBusy(false);
  };
  return (
    <button disabled={busy} onClick={save}>
      {busy ? "저장하는 중…" : "Drive에 저장"}
    </button>
  );
}
