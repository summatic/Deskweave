import { invoke } from "@tauri-apps/api/core";
import { type ReactNode, useCallback, useEffect, useState } from "react";
import type { SpaceInfo } from "../pane.ts";
import { Problem } from "./fields.tsx";
import { sizeText } from "./preferences.ts";

/** Mirrors `Background` in src-tauri/src/background.rs. */
interface Background {
  terminals: number;
  programs: string[];
  engine: boolean;
  working: number;
  scheduled: boolean;
}

/** Mirrors `Storage` in src-tauri/src/storage.rs, in bytes. */
interface Storage {
  cache: number;
  artifacts: number;
  brain: number;
  records: number;
  engine: number;
}

const PLACES: [keyof Storage, string][] = [
  ["engine", "맡긴 작업의 복제본과 기록"],
  ["artifacts", "Artifacts"],
  ["brain", "Second brain"],
  ["records", "대화와 작업 기록"],
];

/** Reads with one command, and again from the answer of each command that changes something. */
function useReport<Report>(command: string, visible: boolean) {
  const [report, setReport] = useState<Report>();
  const [error, setError] = useState("");
  const run = useCallback(async (command: string) => {
    try {
      setReport(await invoke<Report>(command));
      setError("");
    } catch (reason) {
      setError(String(reason));
    }
  }, []);
  useEffect(() => {
    if (visible) void run(command);
  }, [visible, run, command]);
  return { report, error, run };
}

export function UpkeepSettings({ space, visible }: { space: SpaceInfo; visible: boolean }) {
  const work = useReport<Background>("background_work", visible);
  const storage = useReport<Storage>("storage_use", visible);
  const { report: background } = work;
  const { report: sizes } = storage;
  const programs = background?.programs ?? [];
  return (
    <>
      <section>
        <h3>앱을 꺼도 도는 것 · {space.title} 창</h3>
        {background && (
          <>
            <Ending
              name="터미널"
              detail={background.terminals === 0 ? "없음" : `${background.terminals}개${programs.length > 0 ? ` · 실행 중: ${programs.join(", ")}` : ""}`}
              action="모두 끝내기"
              disabled={background.terminals === 0}
              warning={
                programs.length > 0
                  ? `실행 중인 ${programs.join(", ")}도 함께 끝납니다. 되돌릴 수 없습니다.`
                  : "이 창의 터미널을 모두 끝냅니다. 되돌릴 수 없습니다."
              }
              onEnd={() => work.run("background_stop_terminals")}
            />
            <Ending
              name="Evoroute"
              detail={!background.engine ? "꺼져 있음" : background.working > 0 ? `켜져 있음 · 진행 중인 작업 ${background.working}개` : "켜져 있음"}
              action="끝내기"
              disabled={!background.engine || background.working > 0}
              warning={
                background.scheduled
                  ? "예약 실행도 멈춥니다. 앱을 다시 켜거나 작업을 맡기면 다시 시작합니다."
                  : "작업을 맡기거나 워크플로우 화면을 열면 다시 시작합니다."
              }
              onEnd={() => work.run("background_stop_engine")}
            />
          </>
        )}
        {!background && !work.error && <p className="muted">확인하는 중…</p>}
        <Problem>{work.error}</Problem>
      </section>
      <section>
        <h3>저장 공간 · {space.title} 창</h3>
        {sizes && (
          <>
            <Ending
              name="내려받은 패키지와 빌드 캐시"
              detail={sizeText(sizes.cache)}
              action="비우기"
              disabled={sizes.cache < 1000 ** 2}
              warning="다음에 필요할 때 다시 내려받습니다. 지금 설치나 빌드가 돌고 있으면 실패할 수 있습니다. Cargo 로그인과 설정은 남깁니다."
              onEnd={() => storage.run("storage_clear_cache")}
            />
            {PLACES.map(([place, name]) => (
              <div key={place} className="account-row settings-line">
                <span>{name}</span>
                <span className="muted">{sizeText(sizes[place])}</span>
              </div>
            ))}
          </>
        )}
        {!sizes && !storage.error && <p className="muted">크기를 재는 중…</p>}
        <Problem>{storage.error}</Problem>
      </section>
    </>
  );
}

interface EndingProps {
  name: string;
  detail: ReactNode;
  action: string;
  disabled: boolean;
  warning: string;
  onEnd(): Promise<void>;
}

/** Something that the user can end, after one more question. */
function Ending({ name, detail, action, disabled, warning, onEnd }: EndingProps) {
  const [asking, setAsking] = useState(false);
  const [busy, setBusy] = useState(false);
  const end = async () => {
    setAsking(false);
    setBusy(true);
    await onEnd();
    setBusy(false);
  };
  return (
    <div className="account-row">
      <div className="account-head">
        <div className="account-name">
          <strong>{name}</strong>
          <span className="muted">{busy ? "처리하는 중…" : detail}</span>
        </div>
        {!asking && (
          <button disabled={disabled || busy} onClick={() => setAsking(true)}>
            {action}
          </button>
        )}
      </div>
      {asking && (
        <div className="account-step">
          <p>{warning}</p>
          <div className="account-buttons">
            <button onClick={end}>{action}</button>
            <button onClick={() => setAsking(false)}>취소</button>
          </div>
        </div>
      )}
    </div>
  );
}
