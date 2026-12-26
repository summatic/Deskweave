import { invoke } from "@tauri-apps/api/core";
import { getCurrentWebviewWindow } from "@tauri-apps/api/webviewWindow";
import { useState } from "react";
import { ChannelIcon } from "../icons.tsx";
import { usePolling } from "../polling.ts";
import { describeKakao, kakaoNews, type KakaoView } from "./model.ts";

const REFRESH_MS = 5000;

/** What the left menu says about KakaoTalk. Null in the work window, which does not have it. */
export function useKakao(): { status: string; news: string; problem: string } | null {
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
  if (problem) return { status: "읽지 못함", news: "카카오톡 읽지 못함", problem };
  return { status: describeKakao(view), news: kakaoNews(view), problem: view?.problem ?? "" };
}

export function KakaoRow({ status, problem, onOpen }: { status: string; problem: string; onOpen(kind: string): void }) {
  return (
    <button className="quiet row work-row" title={problem} onClick={() => onOpen("kakao")}>
      <ChannelIcon />
      <span className="work-title">카카오톡</span>
      <span className="work-meta">{status}</span>
    </button>
  );
}
