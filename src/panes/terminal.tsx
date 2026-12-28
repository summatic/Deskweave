import { invoke } from "@tauri-apps/api/core";
import { useEffect, useRef, useState } from "react";
import { inputSettings } from "../input-settings.ts";
import { hostOf, type MachineView } from "../machine/model.ts";
import { usePolling } from "../polling.ts";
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

function TerminalPane({ params, setParams, setTitle, setActions, open, visible, active, notify }: PaneProps<TerminalParams>) {
  const host = useRef<HTMLDivElement>(null);
  const view = useRef<TerminalView>(null);
  const [attempt, setAttempt] = useState(0);
  const [ended, setEnded] = useState(false);
  const [problem, setProblem] = useState("");
  useShown(params.terminal, visible);
  const shown = useRef({ terminal: params.terminal, visible });
  shown.current = { terminal: params.terminal, visible };
  useEffect(() => {
    if (visible && params.terminal) markRead(params.terminal);
  }, [visible, params.terminal]);

  useEffect(() => {
    setEnded(false);
    setProblem("");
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
        // The app can open before its other machine is connected, which is no news.
        if (hostOf(params.terminal ?? "")) setProblem(String(error));
        else notify(String(error));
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

  // Another machine that went away comes back by itself, and its terminals went on.
  const machine = hostOf(params.terminal ?? "");
  const away = useRef(false);
  usePolling(ended && machine !== null, params.terminal ?? "", async (isCurrent) => {
    const view = await invoke<MachineView>("machine_view").catch(() => null);
    if (!isCurrent() || view?.machine?.host !== machine) return;
    if (view.state !== "connected") {
      away.current = true;
    } else if (away.current) {
      away.current = false;
      setAttempt((count) => count + 1);
    }
  });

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

  useEffect(() => {
    if (!params.terminal) return;
    setActions([
      // The files of another machine are not here.
      ...(machine ? [] : [{ label: "이 폴더에서 바뀐 코드 보기", run: showChanges }]),
      { label: "최근 출력 복사", title: "줄바꿈으로 잘린 긴 줄을 이어서 복사합니다", run: copyHistory },
    ]);
  }, [params.terminal]);

  return (
    <div className="terminal">
      <div className="terminal-screen" ref={host} />
      {ended && (
        <div className="terminal-ended">
          <span>
            {problem || "터미널 연결이 끝났습니다."}
            {machine && " 네트워크가 끊긴 것이면 저절로 다시 이어집니다."}
          </span>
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
