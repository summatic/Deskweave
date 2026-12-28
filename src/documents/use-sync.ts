import { invoke } from "@tauri-apps/api/core";
import { useCallback, useEffect, useState } from "react";

interface Outcome {
  replaced: string[];
  left_out: string[];
}

function summary({ replaced, left_out }: Outcome): string {
  const lines =
    replaced.length === 0
      ? ["GitHub와 동기화했습니다."]
      : [
          "GitHub와 동기화했습니다. 양쪽에서 바뀐 문서는 저장소의 내용으로 두었습니다. 이 Mac에서 쓴 내용은 저장소 기록에 남아 있습니다.",
          ...replaced,
        ];
  if (left_out.length > 0) lines.push("다음 폴더는 따로 Git 저장소라서 안의 문서를 동기화하지 않았습니다.", ...left_out);
  return lines.join("\n");
}

/** The repository that the window's second brain is synced with. `tell` gets how each action ended. */
export function useSync(visible: boolean, tell: (message: string, failed: boolean) => void) {
  /** `owner/name`, or null while sync is off. */
  const [repository, setRepository] = useState<string | null>();
  const [busy, setBusy] = useState(false);

  const look = useCallback(async () => {
    const remote = await invoke<string | null>("sync_status");
    setRepository(remote && remote.replace("https://github.com/", "").replace(/\.git$/, ""));
  }, []);
  useEffect(() => {
    if (visible) look().catch((reason) => tell(String(reason), true));
  }, [visible, look]);

  /** Whether it worked. */
  const act = async (action: () => Promise<string>) => {
    setBusy(true);
    let done = true;
    try {
      tell(await action(), false);
    } catch (reason) {
      tell(String(reason), true);
      done = false;
    }
    await look().catch(() => setRepository(undefined));
    setBusy(false);
    return done;
  };
  return {
    repository,
    busy,
    run: () => act(async () => summary(await invoke("run_sync"))),
    connect: (repository: string, token: string) =>
      act(async () => summary(await invoke("connect_sync", { repository, token }))),
    disconnect: () =>
      act(async () => {
        await invoke("disconnect_sync");
        return "연결을 끊었습니다. 문서는 폴더와 저장소에 그대로 있습니다.";
      }),
  };
}
