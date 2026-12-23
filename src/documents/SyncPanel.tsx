import { invoke } from "@tauri-apps/api/core";
import { type FormEvent, useEffect, useState } from "react";

interface Outcome {
  replaced: string[];
}

function summary({ replaced }: Outcome): string {
  if (replaced.length === 0) return "GitHub와 동기화했습니다.";
  return [
    "GitHub와 동기화했습니다. 양쪽에서 바뀐 문서는 저장소의 내용으로 두었습니다. 이 Mac에서 쓴 내용은 저장소 기록에 남아 있습니다.",
    ...replaced,
  ].join("\n");
}

/** Connects the window's second brain to one private repository, and syncs when asked. */
export function SyncPanel({ notify }: { notify: (message: string) => void }) {
  const [remote, setRemote] = useState<string | null>(null);
  const [busy, setBusy] = useState(false);

  const act = async (action: () => Promise<string>) => {
    setBusy(true);
    try {
      notify(await action());
    } catch (reason) {
      notify(String(reason));
    }
    setRemote(await invoke<string | null>("sync_status").catch(() => null));
    setBusy(false);
  };
  useEffect(() => {
    invoke<string | null>("sync_status").then(setRemote, (reason) => notify(String(reason)));
  }, []);

  const connect = (event: FormEvent<HTMLFormElement>) => {
    event.preventDefault();
    const form = event.currentTarget;
    const { repository, token } = Object.fromEntries(new FormData(form));
    void act(async () => {
      const outcome = await invoke<Outcome>("connect_sync", { repository, token });
      form.reset();
      return summary(outcome);
    });
  };

  return (
    <details className="documents-sync">
      <summary>GitHub 동기화{remote ? "" : " (꺼짐)"}</summary>
      {remote ? (
        <>
          <p>{remote.replace("https://github.com/", "").replace(/\.git$/, "")}</p>
          <button disabled={busy} onClick={() => act(async () => summary(await invoke("run_sync")))}>
            {busy ? "동기화 중…" : "지금 동기화"}
          </button>
          <button
            disabled={busy}
            onClick={() =>
              act(async () => {
                await invoke("disconnect_sync");
                return "연결을 끊었습니다. 문서는 폴더에 그대로 있습니다.";
              })
            }
          >
            연결 끊기
          </button>
        </>
      ) : (
        <form onSubmit={connect}>
          <p>비공개 저장소 하나에만 Contents 읽기·쓰기 권한이 있는 토큰을 쓰세요.</p>
          <input name="repository" required placeholder="소유자/저장소" aria-label="저장소" />
          <input name="token" type="password" required placeholder="토큰" aria-label="토큰" />
          <button disabled={busy}>{busy ? "연결하는 중…" : "연결"}</button>
        </form>
      )}
    </details>
  );
}
