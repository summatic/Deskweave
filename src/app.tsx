import { invoke } from "@tauri-apps/api/core";
import { useEffect, useRef, useState } from "react";
import { AddMenu } from "./add-menu.tsx";
import { inputSettings } from "./input-settings.ts";
import {
  defaultLayout,
  type Layout,
  loadLayout,
  newProfile,
  panesOf,
  type Profile,
  saveLayout,
  withoutProfile,
} from "./layout.ts";
import type { SpaceInfo } from "./pane.ts";
import { PANES } from "./registry.ts";
import { Sidebar } from "./sidebar.tsx";
import { type Workbench, WorkbenchView } from "./workbench.tsx";

const SAVE_DELAY_MS = 200;

interface AccountStatus {
  claude: string;
  codex: string;
  warnings: string[];
}

export function App() {
  const [space, setSpace] = useState<SpaceInfo>();
  const [layout, setLayout] = useState<Layout>();
  const [notice, setNotice] = useState("");
  const [tracing, setTracing] = useState(false);
  const [checking, setChecking] = useState(false);
  const workbench = useRef<Workbench>(null);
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
      const profile = /^[1-9]$/.test(event.key) && layout?.profiles[Number(event.key) - 1];
      if (!profile) return;
      event.preventDefault();
      setLayout({ ...layout, active: profile.id });
    };
    window.addEventListener("keydown", onKey);
    return () => window.removeEventListener("keydown", onKey);
  }, [layout]);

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

  async function checkAccounts() {
    setChecking(true);
    setNotice("계정을 확인하고 있습니다…");
    try {
      const status = await invoke<AccountStatus>("account_status");
      setNotice(
        [
          `Claude Code: ${status.claude}`,
          `Codex: ${status.codex}`,
          ...status.warnings.map((warning) => `주의: ${warning}`),
        ].join("\n"),
      );
    } catch (error) {
      fail(error);
    }
    setChecking(false);
  }

  return (
    <>
      <header>
        <strong className="space">{space.title}</strong>
        <span className="root">{space.root}</span>
        <span className="spacer" />
        <button onClick={checkAccounts} disabled={checking}>
          계정 확인
        </button>
        <label>
          <input
            type="checkbox"
            defaultChecked={inputSettings.hangulFix}
            onChange={(event) => (inputSettings.hangulFix = event.target.checked)}
          />
          한글 보정
        </label>
        <label title="입력한 글자가 그대로 기록됩니다">
          <input
            type="checkbox"
            checked={tracing}
            onChange={(event) => {
              inputSettings.trace.clear();
              inputSettings.trace.enabled = event.target.checked;
              setTracing(event.target.checked);
            }}
          />
          입력 기록
        </label>
        {tracing && (
          <button
            onClick={() =>
              navigator.clipboard
                .writeText(inputSettings.trace.text())
                .then(() => setNotice("입력 기록을 복사했습니다."), fail)
            }
          >
            기록 복사
          </button>
        )}
        <AddMenu
          layout={layout}
          onOpen={(kind, params) => workbench.current?.open(kind, params)}
          notify={setNotice}
        />
        <button onClick={() => workbench.current?.toggleSide()}>오른쪽 패널</button>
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
            onChange={(panes) => changeProfile(active.id, { panes })}
            onReady={(ready) => (workbench.current = ready)}
          />
        </div>
      </main>
    </>
  );
}
