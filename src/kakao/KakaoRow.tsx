import { invoke } from "@tauri-apps/api/core";
import { getCurrentWebviewWindow } from "@tauri-apps/api/webviewWindow";
import { useState } from "react";
import { ChannelIcon } from "../icons.tsx";
import { usePolling } from "../polling.ts";
import { describeKakao, type KakaoView } from "./model.ts";

const REFRESH_MS = 5000;

/** KakaoTalk in the list on the left. Only the personal window has it. */
export function KakaoRow({ onOpen }: { onOpen(kind: string): void }) {
  const here = getCurrentWebviewWindow().label === "personal";
  const [view, setView] = useState<KakaoView | null>(null);
  const [problem, setProblem] = useState("");
  usePolling(
    here,
    "",
    async (isCurrent) => {
      if (document.hidden) return;
      try {
        const view = await invoke<KakaoView>("kakao_view");
        if (isCurrent()) setView(view);
        setProblem("");
      } catch (error) {
        setProblem(String(error));
      }
    },
    REFRESH_MS,
  );
  if (!here) return null;
  return (
    <button className="quiet row work-row" title={(problem || view?.problem) ?? ""} onClick={() => onOpen("kakao")}>
      <ChannelIcon />
      <span className="work-title">카카오톡</span>
      <span className="work-meta">{problem ? "읽지 못함" : describeKakao(view)}</span>
    </button>
  );
}
