import { invoke } from "@tauri-apps/api/core";
import { useState } from "react";
import type { SpaceInfo } from "../pane.ts";
import { Check, Problem, useSaved } from "./fields.tsx";
import { clockText, minutesOf, type Notices, type Preferences, type Quiet, USUAL_QUIET } from "./preferences.ts";

export function NotificationSettings({ space }: { space: SpaceInfo }) {
  const { value: notices, change, error } = useSaved(
    async () => (await invoke<Preferences>("preferences")).notices,
    (notices) => invoke("save_notices", { notices }),
  );
  const [tried, setTried] = useState("");
  if (!notices) return <Problem>{error}</Problem>;
  const { quiet } = notices;
  const set = (part: Partial<Notices>) => void change(part);
  const setQuiet = (part: { [Key in keyof Quiet]?: number | null }) => {
    if (Object.values(part).includes(null)) return;
    set({ quiet: { ...quiet!, ...(part as Partial<Quiet>) } });
  };
  const time = (name: keyof Quiet, label: string) => (
    <input
      type="time"
      aria-label={label}
      value={clockText(quiet![name])}
      onChange={(event) => setQuiet({ [name]: minutesOf(event.target.value) })}
    />
  );
  return (
    <>
      <section>
        <h3>Mac 알림 · {space.title} 창에만 적용됩니다</h3>
        <Check checked={notices.answer} onChange={(answer) => set({ answer })}>
          내 답이나 승인을 기다릴 때
        </Check>
        <Check checked={notices.done} onChange={(done) => set({ done })}>
          작업이 끝나거나 실패했을 때
        </Check>
        <Check checked={notices.stuck} onChange={(stuck) => set({ stuck })}>
          예약을 시작하지 못했거나 사용량을 기다릴 때
        </Check>
        <Check checked={notices.sound} onChange={(sound) => set({ sound })}>
          소리 내기
        </Check>
      </section>
      <section>
        <h3>방해 금지 시간</h3>
        <Check
          checked={quiet !== null}
          onChange={(on) => set({ quiet: on ? USUAL_QUIET : null })}
          hint="이 시간에 생긴 일은 나중에도 알림으로 오지 않습니다. Dock 숫자와 피드백 목록에는 그대로 나옵니다."
        >
          매일 정한 시간에는 알리지 않기
        </Check>
        {quiet && (
          <div className="settings-times">
            {time("from", "방해 금지 시작")}부터 {time("to", "방해 금지 끝")}까지
          </div>
        )}
      </section>
      <Problem>{error}</Problem>
      <section>
        <h3>확인</h3>
        <div className="settings-line">
          <span>
            알림이 오지 않으면 Mac의 시스템 설정 → 알림에서 Deskweave를 허용했는지 확인하세요.
            {tried && <small role="status">{tried}</small>}
          </span>
          <button
            onClick={() =>
              invoke("try_notice").then(
                () => setTried("보냈습니다."),
                (reason) => setTried(String(reason)),
              )
            }
          >
            시험 알림 보내기
          </button>
        </div>
      </section>
    </>
  );
}
