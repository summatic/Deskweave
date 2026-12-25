import { invoke } from "@tauri-apps/api/core";
import { useEffect, useRef, useState } from "react";
import { inputSettings } from "../input-settings.ts";
import { useShown } from "../inbox/store.ts";
import { markOutput, markRead } from "../terminal-output.ts";
import { definePane, type PaneProps } from "../pane.ts";
import { TerminalView } from "../terminal.ts";
import { uiSettings } from "../ui-settings.ts";
import { terminalTitle } from "../work/items.ts";

export interface TerminalParams {
  /** The Herdr ID of the terminal, for example `w1:p3`. */
  terminal: string;
}

const HISTORY_LINES = 2000;

function TerminalPane({ params, setParams, setTitle, open, visible, active, notify }: PaneProps<TerminalParams>) {
  const host = useRef<HTMLDivElement>(null);
  const view = useRef<TerminalView>(null);
  const [attempt, setAttempt] = useState(0);
  const [ended, setEnded] = useState(false);
  useShown(params.terminal, visible);
  const shown = useRef({ terminal: params.terminal, visible });
  shown.current = { terminal: params.terminal, visible };
  useEffect(() => {
    if (visible && params.terminal) markRead(params.terminal);
  }, [visible, params.terminal]);

  useEffect(() => {
    setEnded(false);
    const current = new TerminalView(host.current!, {
      hangulFix: () => uiSettings().hangulFix,
      onSend: (text) => inputSettings.trace.sent(text),
      onOutput: () => {
        const { terminal, visible } = shown.current;
        if (terminal && !visible) markOutput(terminal);
      },
      onClosed: () => setEnded(true),
      onError: notify,
    });
    view.current = current;
    let left = false;
    current.connect(params.terminal).then(
      (terminal) => {
        if (left) return;
        setParams({ terminal });
        setTitle(terminalTitle(terminal));
      },
      (error) => {
        if (left) return;
        notify(String(error));
        setEnded(true);
      },
    );
    return () => {
      left = true;
      current.dispose();
    };
    // The terminal is chosen once per attempt. Later changes of `params` come from here.
  }, [attempt]);

  useEffect(() => {
    if (active) view.current?.focus();
  }, [active, attempt]);

  async function copyHistory() {
    try {
      const text = await view.current!.history(HISTORY_LINES);
      await navigator.clipboard.writeText(text);
      notify(`최근 출력 ${text.split("\n").length}줄을 복사했습니다.`);
    } catch (error) {
      notify(String(error));
    }
    view.current?.focus();
  }

  /** Agents started by hand change the files right where the terminal is. */
  async function showChanges() {
    try {
      const folder = await invoke<string>("terminal_folder", { terminal: params.terminal });
      open("changes", { folder });
    } catch (error) {
      notify(String(error));
    }
  }

  return (
    <div className="terminal">
      <div className="terminal-screen" ref={host} />
      <div className="terminal-tools">
        <button
          title="이 터미널의 폴더에서 바뀐 코드를 봅니다"
          disabled={!params.terminal}
          onClick={showChanges}
        >
          변경 보기
        </button>
        <button title="줄바꿈으로 잘린 긴 줄을 이어서 복사합니다" onClick={copyHistory}>
          최근 출력 복사
        </button>
      </div>
      {ended && (
        <div className="terminal-ended">
          터미널 연결이 끝났습니다.
          <button onClick={() => setAttempt(attempt + 1)}>다시 열기</button>
        </div>
      )}
    </div>
  );
}

export default definePane<TerminalParams>({
  title: "터미널",
  key: "terminal",
  component: TerminalPane,
  async beforeClose({ terminal }) {
    if (!terminal) return;
    const program = await invoke<string | null>("close_terminal", { terminal, force: false });
    if (program === null) return;
    return {
      text: `${terminalTitle(terminal)}에서 ${program} 실행 중입니다. 화면에서만 닫으면 계속 실행되고, 왼쪽 작업 목록에서 다시 열 수 있습니다.`,
      endLabel: "끝내고 닫기",
      end: () => invoke("close_terminal", { terminal, force: true }),
    };
  },
});
