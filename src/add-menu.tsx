import { invoke } from "@tauri-apps/api/core";
import { useState } from "react";
import { type Layout, panesOf } from "./layout.ts";
import { type TerminalParams, terminalTitle } from "./panes/terminal.tsx";
import { Popover } from "./popover.tsx";
import { PANES } from "./registry.ts";

interface RunningTerminal {
  terminal: string;
  program: string | null;
}

interface AddMenuProps {
  layout: Layout;
  onOpen(kind: string, params?: object): void;
  notify(message: string): void;
}

/** Lists every kind of pane, and the terminals that still run without a pane in any profile. */
export function AddMenu({ layout, onOpen, notify }: AddMenuProps) {
  const [terminals, setTerminals] = useState<RunningTerminal[]>([]);

  async function refresh() {
    try {
      setTerminals(await invoke<RunningTerminal[]>("list_terminals"));
    } catch (error) {
      notify(String(error));
    }
  }

  async function end(terminal: string) {
    try {
      await invoke("close_terminal", { terminal, force: true });
    } catch (error) {
      notify(String(error));
    }
    await refresh();
  }

  const shown = new Set(
    layout.profiles
      .flatMap(panesOf)
      .filter((pane) => pane.kind === "terminal")
      .map((pane) => (pane.params as Partial<TerminalParams>).terminal),
  );
  const hidden = terminals.filter(({ terminal }) => !shown.has(terminal));

  return (
    <Popover label="창 추가" onOpen={refresh}>
      {(close) => {
        const choose = (kind: string, params?: object) => {
          close();
          onOpen(kind, params);
        };
        return (
          <>
            {[...PANES].map(([kind, pane]) => (
              <button key={kind} onClick={() => choose(kind)}>
                {pane.title}
              </button>
            ))}
            {hidden.length > 0 && <div className="menu-title">화면에 없는 터미널</div>}
            {hidden.map(({ terminal, program }) => (
              <div key={terminal} className="menu-row">
                <button onClick={() => choose("terminal", { terminal })}>
                  {terminalTitle(terminal)}
                  {program && ` · ${program}`}
                </button>
                <button onClick={() => end(terminal)}>끝내기</button>
              </div>
            ))}
          </>
        );
      }}
    </Popover>
  );
}
