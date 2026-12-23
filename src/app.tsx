import { invoke } from "@tauri-apps/api/core";
import { useCallback, useEffect, useRef, useState } from "react";
import { AddMenu } from "./add-menu.tsx";
import { Logo, SettingsIcon, SidePanelIcon } from "./icons.tsx";
import { InboxMenu } from "./inbox/InboxMenu.tsx";
import { startInbox } from "./inbox/store.ts";
import { inputSettings } from "./input-settings.ts";
import {
  defaultLayout,
  type Layout,
  loadLayout,
  newProfile,
  panesOf,
  profileShowing,
  type Profile,
  saveLayout,
  withoutProfile,
} from "./layout.ts";
import type { SpaceInfo } from "./pane.ts";
import { PANES } from "./registry.ts";
import { Settings } from "./settings.tsx";
import { Sidebar } from "./sidebar.tsx";
import { StatusBar } from "./status-bar.tsx";
import { useAccounts } from "./use-accounts.ts";
import { type Workbench, WorkbenchView } from "./workbench.tsx";

const SAVE_DELAY_MS = 200;

export function App() {
  const [space, setSpace] = useState<SpaceInfo>();
  const [layout, setLayout] = useState<Layout>();
  const [notice, setNotice] = useState("");
  const [tracing, setTracing] = useState(false);
  const [settingsOpen, setSettingsOpen] = useState(false);
  const accounts = useAccounts();
  const workbench = useRef<Workbench>(null);
  /** What to show once the workbench of another profile is there. */
  const pending = useRef<() => void>(null);
  const fail = (error: unknown) => setNotice(String(error));

  useEffect(() => {
    invoke<SpaceInfo>("space_info").then((info) => {
      document.documentElement.dataset.space = info.id;
      setSpace(info);
    }, fail);
    loadLayout()
      .catch(fail)
      .then((saved) => setLayout(saved || defaultLayout()));
  }, []);

  useEffect(() => {
    if (!layout) return;
    const timer = setTimeout(() => saveLayout(layout).catch(fail), SAVE_DELAY_MS);
    return () => clearTimeout(timer);
  }, [layout]);

  useEffect(() => {
    const onKey = (event: KeyboardEvent) => {
      if (!event.metaKey || event.ctrlKey || event.altKey || event.shiftKey) return;
      if (event.key === ",") {
        event.preventDefault();
        setSettingsOpen(true);
        return;
      }
      const profile = /^[1-9]$/.test(event.key) && layout?.profiles[Number(event.key) - 1];
      if (!profile) return;
      event.preventDefault();
      setLayout({ ...layout, active: profile.id });
    };
    window.addEventListener("keydown", onKey);
    return () => window.removeEventListener("keydown", onKey);
  }, [layout]);

  // The latest layout, for calls that come from outside of a render.
  const current = useRef(layout);
  current.current = layout;
  const reveal = useCallback((kind: string, params: object) => {
    const layout = current.current;
    if (!layout) return;
    const show = () => workbench.current?.open(kind, params);
    const target = profileShowing(layout, kind, params);
    if (!target || target.id === layout.active) return show();
    pending.current = show;
    setLayout({ ...layout, active: target.id });
  }, []);

  useEffect(() => startInbox(({ open }) => reveal(open.kind, open.params)), []);

  if (!space || !layout) return <div className="notice">{notice}</div>;
  const active = layout.profiles.find((profile) => profile.id === layout.active)!;

  function changeProfile(id: string, change: Partial<Profile>) {
    setLayout((layout) => ({
      ...layout!,
      profiles: layout!.profiles.map((profile) =>
        profile.id === id ? { ...profile, ...change } : profile,
      ),
    }));
  }

  function addProfile() {
    const profile = newProfile(`프로필 ${layout!.profiles.length + 1}`);
    setLayout({ active: profile.id, profiles: [...layout!.profiles, profile] });
  }

  async function removeProfile(profile: Profile) {
    setLayout(withoutProfile(layout!, profile.id));
    try {
      const messages = await Promise.all(
        panesOf(profile).map(({ kind, params }) => PANES.get(kind)?.onClose?.(params)),
      );
      setNotice(messages.filter(Boolean).join("\n"));
    } catch (error) {
      fail(error);
    }
  }

  return (
    <>
      <header className="titlebar" data-tauri-drag-region>
        <Logo personal="var(--personal)" work="var(--work)" />
        <strong className="space">{space.title}</strong>
        <span className="root">{space.root}</span>
        <span className="spacer" data-tauri-drag-region />
        {tracing && (
          <button
            title="입력한 글자를 기록하고 있습니다. 누르면 기록을 복사합니다."
            onClick={() =>
              navigator.clipboard
                .writeText(inputSettings.trace.text())
                .then(() => setNotice("입력 기록을 복사했습니다."), fail)
            }
          >
            기록 복사
          </button>
        )}
        <InboxMenu onOpen={({ open }) => reveal(open.kind, open.params)} />
        <AddMenu
          layout={layout}
          onOpen={(kind, params) => workbench.current?.open(kind, params)}
          notify={setNotice}
        />
        <button aria-label="환경설정" title="환경설정 (⌘,)" onClick={() => setSettingsOpen(true)}>
          <SettingsIcon />
        </button>
        <button
          aria-label="오른쪽 패널"
          title="오른쪽 패널"
          onClick={() => workbench.current?.toggleSide()}
        >
          <SidePanelIcon />
        </button>
      </header>
      {notice && (
        <div className="notice" role="status">
          <span>{notice}</span>
          <button aria-label="알림 닫기" onClick={() => setNotice("")}>
            ×
          </button>
        </div>
      )}
      <main>
        <Sidebar
          layout={layout}
          onSelect={(id) => setLayout({ ...layout, active: id })}
          onAdd={addProfile}
          onRename={(id, name) => changeProfile(id, { name })}
          onRemove={(id) =>
            removeProfile(layout.profiles.find((profile) => profile.id === id)!)
          }
        />
        <div className="workbench">
          <WorkbenchView
            key={active.id}
            space={space}
            profile={active}
            notify={setNotice}
            reveal={reveal}
            onChange={(panes) => changeProfile(active.id, { panes })}
            onReady={(ready) => {
              workbench.current = ready;
              pending.current?.();
              pending.current = null;
            }}
          />
        </div>
      </main>
      <StatusBar accounts={accounts} onOpenSettings={() => setSettingsOpen(true)} />
      {settingsOpen && (
        <Settings
          space={space}
          accounts={accounts}
          tracing={tracing}
          onTrace={(on) => {
            inputSettings.trace.clear();
            inputSettings.trace.enabled = on;
            setTracing(on);
          }}
          onClose={() => setSettingsOpen(false)}
        />
      )}
    </>
  );
}
