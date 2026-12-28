import { createContext, useEffect, useRef, useState } from "react";
import { AccountSettings } from "./account-settings.tsx";
import { CloseIcon } from "./icons.tsx";
import type { SpaceInfo } from "./pane.ts";
import { AgentSettings } from "./settings/Agents.tsx";
import { BrainSettings } from "./settings/Brain.tsx";
import { Connections } from "./settings/Connections.tsx";
import { DisplaySettings } from "./settings/Display.tsx";
import { GeneralSettings } from "./settings/General.tsx";
import { NetworkSettings } from "./settings/Network.tsx";
import { NotificationSettings } from "./settings/Notifications.tsx";
import { UpkeepSettings } from "./settings/Upkeep.tsx";
import type { Accounts } from "./use-accounts.ts";
import "./settings.css";

const TABS = [
  ["general", "일반"],
  ["display", "화면과 입력"],
  ["accounts", "계정과 연결"],
  ["brain", "Second brain"],
  ["agents", "에이전트"],
  ["notifications", "알림"],
  ["upkeep", "관리"],
] as const;

export type Tab = (typeof TABS)[number][0];

/** Opens the settings from anywhere in the window. */
export const SettingsContext = createContext<(tab: Tab) => void>(() => {});

interface SettingsProps {
  /** The tab to begin with. */
  first: Tab;
  space: SpaceInfo;
  accounts: Accounts;
  onRename(title: string): void;
  tracing: boolean;
  onTrace(on: boolean): void;
  onOpen(kind: string): void;
  onClose(): void;
}

/** Stays open while the user signs in with the browser, so only its own controls close it. */
export function Settings({ first, space, accounts, onRename, tracing, onTrace, onOpen, onClose }: SettingsProps) {
  const dialog = useRef<HTMLDialogElement>(null);
  const [tab, setTab] = useState(first);
  useEffect(() => dialog.current!.showModal(), []);

  const contents: Record<Tab, React.ReactNode> = {
    general: <GeneralSettings space={space} onRename={onRename} />,
    display: <DisplaySettings tracing={tracing} onTrace={onTrace} />,
    accounts: (
      <>
        <AccountSettings space={space} accounts={accounts} />
        <Connections
          space={space}
          visible={tab === "accounts"}
          onOpen={(kind) => {
            onOpen(kind);
            dialog.current!.close();
          }}
        />
        <NetworkSettings />
      </>
    ),
    brain: <BrainSettings space={space} visible={tab === "brain"} />,
    agents: <AgentSettings space={space} />,
    notifications: <NotificationSettings space={space} />,
    upkeep: <UpkeepSettings space={space} visible={tab === "upkeep"} />,
  };
  return (
    <dialog ref={dialog} className="settings" aria-label="환경설정" onClose={onClose}>
      <header>
        <h2>환경설정</h2>
        <button className="quiet" aria-label="환경설정 닫기" onClick={() => dialog.current!.close()}>
          <CloseIcon />
        </button>
      </header>
      <div className="settings-body">
        <nav aria-label="환경설정 종류">
          {TABS.map(([id, name]) => (
            <button key={id} className="quiet row" aria-current={tab === id ? "page" : undefined} onClick={() => setTab(id)}>
              {name}
            </button>
          ))}
        </nav>
        {/* All stay, because a sign-in goes on and typed text is kept behind another tab. */}
        {TABS.map(([id]) => (
          <div key={id} className="settings-tab" hidden={tab !== id}>
            {contents[id]}
          </div>
        ))}
      </div>
    </dialog>
  );
}
