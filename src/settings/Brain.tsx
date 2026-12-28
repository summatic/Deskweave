import { invoke } from "@tauri-apps/api/core";
import { type FormEvent, useEffect, useState } from "react";
import { useSync } from "../documents/use-sync.ts";
import type { SpaceInfo } from "../pane.ts";
import { Problem } from "./fields.tsx";

/** Mirrors `Brain` in src-tauri/src/brain.rs. */
export interface Brain {
  folder: string;
  chosen: boolean;
  missing: boolean;
}

/** Mirrors `Change` there. */
export interface Change {
  folder: string;
  terminals: number;
  programs: string[];
}

/** Chooses the window's second brain: its folder, and the repository that it is synced with. */
export function BrainSettings({ space, visible }: { space: SpaceInfo; visible: boolean }) {
  return (
    <>
      <Folder space={space} visible={visible} />
      <Repository space={space} visible={visible} />
    </>
  );
}

function Folder({ space, visible }: { space: SpaceInfo; visible: boolean }) {
  const [brain, setBrain] = useState<Brain>();
  /** Waits for the user's yes. `wanted` is null for the folder that the app made. */
  const [asking, setAsking] = useState<Change & { wanted: string | null }>();
  const [busy, setBusy] = useState(false);
  const [error, setError] = useState("");

  const act = async (action: () => Promise<void>) => {
    setBusy(true);
    setError("");
    try {
      await action();
    } catch (reason) {
      setError(String(reason));
    }
    setBusy(false);
  };
  useEffect(() => {
    if (visible) void act(async () => setBrain(await invoke<Brain>("brain_folder")));
  }, [visible]);

  const check = async (wanted: string | null) => {
    const change = await invoke<Change>("check_brain_folder", { folder: wanted });
    if (change.folder !== brain?.folder) setAsking({ ...change, wanted });
  };
  const pick = () =>
    act(async () => {
      const picked = await invoke<string | null>("pick_brain_folder");
      if (picked !== null) await check(picked);
    });
  const change = () =>
    act(async () => {
      const wanted = asking!.wanted;
      setAsking(undefined);
      setBrain(await invoke<Brain>("set_brain_folder", { folder: wanted }));
    });

  return (
    <section>
      <h3>폴더 · {space.title} 창에만 적용됩니다</h3>
      <div className="account-row">
        <div className="account-head">
          <div className="account-name">
            <strong>{brain?.folder ?? "확인하는 중…"}</strong>
            {brain?.missing ? (
              <span className="error">폴더를 찾지 못했습니다. 옮겼다면 다시 골라 주세요.</span>
            ) : (
              <span className="muted">이 창의 에이전트만 읽고 쓸 수 있습니다.</span>
            )}
          </div>
          {!asking && brain?.chosen && (
            <button disabled={busy} onClick={() => act(() => check(null))}>
              처음 폴더로
            </button>
          )}
          {!asking && (
            <button disabled={busy || !brain} onClick={pick}>
              {busy ? "처리하는 중…" : "다른 폴더 고르기"}
            </button>
          )}
        </div>
        {asking && (
          <div className="account-step">
            <p>
              <strong>{asking.folder}</strong>
            </p>
            <p>이 폴더로 바꿉니다. 지금 폴더의 문서는 옮기거나 지우지 않습니다.</p>
            {asking.terminals > 0 && (
              <p>
                {asking.programs.length > 0
                  ? `두 창의 터미널 ${asking.terminals}개와 실행 중인 ${asking.programs.join(", ")}도 함께 끝납니다. 되돌릴 수 없습니다.`
                  : `두 창의 터미널 ${asking.terminals}개가 끝납니다. 되돌릴 수 없습니다.`}{" "}
                이미 켜진 터미널은 바뀐 차단 규칙을 따르지 않기 때문입니다.
              </p>
            )}
            <div className="account-buttons">
              <button className="primary" onClick={change}>
                {asking.terminals > 0 ? "터미널을 끝내고 바꾸기" : "이 폴더로 바꾸기"}
              </button>
              <button onClick={() => setAsking(undefined)}>취소</button>
            </div>
          </div>
        )}
        <Problem>{error}</Problem>
      </div>
    </section>
  );
}

function Repository({ space, visible }: { space: SpaceInfo; visible: boolean }) {
  const [result, setResult] = useState({ text: "", failed: false });
  const { repository, busy, run, connect, disconnect } = useSync(visible, (text, failed) => setResult({ text, failed }));
  const [changing, setChanging] = useState(false);

  const submit = async (event: FormEvent<HTMLFormElement>) => {
    event.preventDefault();
    const { repository, token } = Object.fromEntries(new FormData(event.currentTarget)) as Record<string, string>;
    if (await connect(repository, token)) setChanging(false);
  };

  return (
    <section>
      <h3>GitHub 동기화 · {space.title} 창에만 적용됩니다</h3>
      <div className="account-row">
        <div className="account-head">
          <div className="account-name">
            <strong>{repository ?? (repository === null ? "꺼짐" : "확인하는 중…")}</strong>
            <span className="muted">
              {repository ? "‘지금 동기화’를 누를 때만 맞춥니다." : "비공개 저장소를 연결하면 그 저장소가 정본이 됩니다."}
            </span>
          </div>
          {repository && !changing && (
            <>
              <button className="primary" disabled={busy} onClick={run}>
                {busy ? "동기화 중…" : "지금 동기화"}
              </button>
              <button disabled={busy} onClick={() => setChanging(true)}>
                저장소 바꾸기
              </button>
              <button className="quiet muted" disabled={busy} onClick={disconnect}>
                연결 끊기
              </button>
            </>
          )}
        </div>
        {(repository === null || changing) && (
          <form className="account-step" onSubmit={submit}>
            <p>그 저장소 하나에만 Contents 읽기·쓰기 권한이 있는 토큰을 쓰세요. 토큰은 키체인에 저장합니다.</p>
            {changing && <p>폴더의 문서를 새 저장소와 합칩니다. 앞의 저장소에 있는 문서는 그대로 남습니다.</p>}
            <input name="repository" required placeholder="소유자/저장소" aria-label="저장소" spellCheck={false} />
            <input name="token" type="password" required placeholder="토큰" aria-label="토큰" />
            <div className="account-buttons">
              <button className="primary" disabled={busy}>
                {busy ? "연결하는 중…" : "연결하고 동기화"}
              </button>
              {changing && (
                <button type="button" disabled={busy} onClick={() => setChanging(false)}>
                  취소
                </button>
              )}
            </div>
          </form>
        )}
        {result.failed ? <Problem>{result.text}</Problem> : result.text && <p className="settings-result" role="status">{result.text}</p>}
      </div>
    </section>
  );
}
