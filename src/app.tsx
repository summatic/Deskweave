import { invoke } from "@tauri-apps/api/core";
import { type CSSProperties, useCallback, useEffect, useRef, useState } from "react";
import { CloseDialog } from "./close-dialog.tsx";
import { useWaiting } from "./feedback/use-waiting.ts";
import { CloseIcon, Logo, SettingsIcon } from "./icons.tsx";
import { markSeen, startInbox, useInbox } from "./inbox/store.ts";
import { inputSettings } from "./input-settings.ts";
import {
  defaultLayout,
  frontPanes,
  type Layout,
  loadLayout,
  opened,
  panesOf,
  saveLayout,
  toggled,
  type Zone,
  type ZoneName,
  zoneOf,
} from "./layout.ts";
import type { CloseQuestion, SpaceInfo } from "./pane.ts";
import { Resizer } from "./resizer.tsx";
import { Chat } from "./secretary/Chat.tsx";
import { startChat, useChat } from "./secretary/store.ts";
import { Settings, SettingsContext, type Tab } from "./settings.tsx";
import { type Command, commandOf, withKeys } from "./shortcuts.ts";
import { StatusBar } from "./status-bar.tsx";
import { useUnreadTerminals } from "./terminal-output.ts";
import { AccountContext, useAccounts } from "./use-accounts.ts";
import { failedRuns, isAbout, itemOf, workItems } from "./work/items.ts";
import { loadListing, useListing } from "./work/listing.ts";
import { useWork, WorkContext } from "./work/use-work.ts";
import { WorkMenu } from "./work/WorkMenu.tsx";
import { WorkbenchView, type ZoneTabs } from "./workbench.tsx";

const SAVE_DELAY_MS = 200;
const LEAST_HEIGHT = 140;
const LEAST_WIDTH = 260;

const focusComposer = () => document.querySelector<HTMLElement>(".composer textarea")?.focus();

export function App() {
  const [space, setSpace] = useState<SpaceInfo>();
  const [layout, setLayout] = useState<Layout>();
  const [notice, setNotice] = useState("");
  const [tracing, setTracing] = useState(false);
  const [settings, setSettings] = useState<Tab>();
  /** The zone that takes the place of the conversation. */
  const [large, setLarge] = useState<ZoneName>();
  const [closing, setClosing] = useState<{ question: CloseQuestion; answer(close: boolean): void }>();
  const tabs = useRef<Partial<Record<ZoneName, ZoneTabs | null>>>({});
  /** The zone the user clicked or typed in last, which the keys for tabs are about. */
  const used = useRef<ZoneName>(undefined);
  const accounts = useAccounts();
  const work = useWork();
  const inbox = useInbox();
  const chat = useChat();
  const listing = useListing();
  const unread = useUnreadTerminals();
  const waiting = useWaiting().count;
  const fail = (error: unknown) => setNotice(String(error));

  useEffect(() => {
    invoke<SpaceInfo>("space_info").then((info) => {
      document.documentElement.dataset.space = info.id;
      setSpace(info);
    }, fail);
    loadListing().catch(fail);
    loadLayout().then(setLayout, (error) => {
      fail(error);
      setLayout(defaultLayout());
    });
  }, []);

  useEffect(() => {
    if (!layout) return;
    const timer = setTimeout(() => saveLayout(layout).catch(fail), SAVE_DELAY_MS);
    return () => clearTimeout(timer);
  }, [layout]);

  const change = useCallback((next: (layout: Layout) => Layout) => setLayout((layout) => layout && next(layout)), []);
  const changeZone = (name: ZoneName, next: (zone: Zone) => Partial<Zone>) =>
    change((layout) => ({ ...layout, [name]: { ...layout[name], ...next(layout[name]) } }));
  const open = useCallback(
    (kind: string, params?: object) => {
      const name = zoneOf(kind);
      used.current = name;
      // The enlarged side zone covers the work zone, and what was asked for would open unseen.
      if (name === "work") setLarge((large) => (large === "side" ? undefined : large));
      change((layout) => opened(layout, kind, params));
    },
    [change],
  );
  const ask = useCallback(
    (question: CloseQuestion) => new Promise<boolean>((answer) => setClosing({ question, answer })),
    [],
  );
  const toggle = (name: ZoneName) => {
    if (!layout) return;
    const covered = name === "work" && large === "side" && layout.side.open;
    if (covered) setLarge(undefined);
    if (covered && layout.work.open) return;
    if (!layout[name].open) used.current = name;
    else if (used.current === name) {
      used.current = undefined;
      focusComposer();
    }
    change((layout) => toggled(layout, name));
  };
  const showFeedback = useCallback(() => open("feedback"), [open]);

  const run = (command: Command) => {
    const zone = used.current && layout?.[used.current].open ? used.current : undefined;
    if (command === "settings") setSettings("general");
    else if (command === "work" || command === "side") toggle(command);
    else if (command === "terminal") open("terminal");
    else if (command === "large") {
      const wanted = zone ?? (layout?.work.open ? "work" : undefined);
      setLarge(large && layout?.[large].open ? undefined : wanted);
    } else if (!zone) return;
    else if (command === "close") tabs.current[zone]?.close();
    else if (command === "previous" || command === "next") tabs.current[zone]?.step(command === "next" ? 1 : -1);
    else if (zone === "work") tabs.current.work?.split(command);
  };
  const latestRun = useRef(run);
  latestRun.current = run;

  useEffect(() => {
    const onKey = (event: KeyboardEvent) => {
      const command = commandOf(event);
      if (!command) return;
      // Before the terminal, which takes any Enter for its own.
      event.preventDefault();
      event.stopPropagation();
      if (!event.repeat && !document.querySelector("dialog[open]")) latestRun.current(command);
    };
    const onUse = ({ target }: Event) => {
      const zone = target instanceof Element ? target.closest<HTMLElement>("main, .zone") : null;
      if (zone) used.current = zone.dataset.zone as ZoneName | undefined;
    };
    window.addEventListener("keydown", onKey, true);
    window.addEventListener("focusin", onUse);
    window.addEventListener("pointerdown", onUse, true);
    return () => {
      window.removeEventListener("keydown", onKey, true);
      window.removeEventListener("focusin", onUse);
      window.removeEventListener("pointerdown", onUse, true);
    };
  }, []);

  useEffect(
    () =>
      startInbox(({ open: { kind, params }, turn }) => {
        if (kind !== "task" && kind !== "send") open(kind, params);
        // The conversation, which is always there, shows what has ended.
        else if (turn === "answer") showFeedback();
      }),
    [open, showFeedback],
  );
  useEffect(startChat, []);

  if (!space || !layout) return <div className="notice">{notice}</div>;

  const items = workItems({ ...work, tasks: chat.tasks, agents: inbox.items, listing });
  const inFront = (["work", "side"] as const)
    .filter((name) => layout[name].open && !(name === "work" && large === "side" && layout.side.open))
    .flatMap((name) => frontPanes(layout[name]));

  const zoneView = (name: ZoneName) => {
    const zone = layout[name];
    // Hidden terminals stay connected, so that they can tell that they have new output.
    if (!zone.open && !panesOf(zone).some(({ kind }) => kind === "terminal")) return null;
    const isLarge = zone.open && large === name;
    const { innerWidth, innerHeight } = window;
    const [least, most] = name === "work" ? [LEAST_HEIGHT, innerHeight * 0.7] : [LEAST_WIDTH, innerWidth * 0.5];
    return (
      <section
        className={`zone ${name}`}
        data-zone={name}
        aria-label={name === "work" ? "작업면" : "오른쪽 패널"}
        data-open={zone.open}
        data-large={isLarge}
        inert={!zone.open}
        style={{ "--size": `${zone.size}px` } as CSSProperties}
      >
        {zone.open && !isLarge && (
          <Resizer
            edge={name === "work" ? "top" : "left"}
            label={name === "work" ? "작업면 높이" : "오른쪽 패널 너비"}
            size={zone.size}
            onResize={(size) => changeZone(name, () => ({ size: Math.round(Math.min(most, Math.max(least, size))) }))}
            onReset={() => changeZone(name, () => ({ size: defaultLayout()[name].size }))}
          />
        )}
        <div className="workbench">
          <WorkbenchView
            ref={(handle) => void (tabs.current[name] = handle)}
            name={name}
            items={items}
            zone={zone}
            space={space}
            shown={zone.open}
            large={isLarge}
            onLarge={(large) => setLarge(large ? name : undefined)}
            onHide={() => toggle(name)}
            notify={setNotice}
            open={open}
            ask={ask}
            onChange={(panes) => changeZone(name, () => ({ panes }))}
            onOpened={(done) => changeZone(name, ({ queue }) => ({ queue: queue.filter((pane) => !done.includes(pane)) }))}
            onEmpty={() => changeZone(name, () => ({ open: false }))}
          />
        </div>
      </section>
    );
  };

  return (
    <AccountContext value={accounts.status}>
      <WorkContext value={{ items, engine: work.engine, refresh: work.refresh }}>
        <SettingsContext value={setSettings}>
          <header className="titlebar" data-tauri-drag-region>
            <Logo personal="var(--personal)" work="var(--work)" />
            <strong className="space">{space.title}</strong>
            <span className="root">{space.root}</span>
            <span className="spacer" data-tauri-drag-region />
            {tracing && (
              <button
                className="quiet"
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
            <button className="quiet" aria-pressed={layout.work.open} title={withKeys("작업면 열고 숨기기", "work")} onClick={() => toggle("work")}>
              작업면
              {!layout.work.open && unread.size > 0 && <span className="unread" role="img" aria-label="새 출력" title="새 출력" />}
            </button>
            <button className="quiet" aria-pressed={layout.side.open} title={withKeys("피드백, Artifacts, Second brain", "side")} onClick={() => toggle("side")}>
              오른쪽 패널 {waiting > 0 && <span className="count">{waiting}</span>}
            </button>
            <button className="quiet" aria-label="환경설정" title={withKeys("환경설정", "settings")} onClick={() => setSettings("general")}>
              <SettingsIcon />
            </button>
          </header>
          {notice && (
            <div className="notice" role="status">
              <span>{notice}</span>
              <button className="quiet" aria-label="알림 닫기" onClick={() => setNotice("")}>
                <CloseIcon />
              </button>
            </div>
          )}
          <main>
            <WorkMenu
              secretary={chat.secretary}
              work={work}
              items={items}
              current={new Set(inFront.flatMap((pane) => itemOf(pane, items)?.key ?? []))}
              onOpen={open}
              onSecretary={() => {
                setLarge(undefined);
                focusComposer();
              }}
              onRemoved={(item) => {
                work.refresh();
                inbox.items.filter((news) => isAbout(news, item)).forEach(markSeen);
              }}
              notify={setNotice}
            />
            <div className="stage" data-large={large && layout[large].open ? large : undefined}>
              <Chat
                waiting={inFront.some(({ kind }) => kind === "feedback") ? 0 : waiting}
                failed={failedRuns(inbox.items, inbox.seen, work.missions)}
                onOpen={open}
                onFeedback={showFeedback}
                notify={setNotice}
              />
              {zoneView("work")}
              {zoneView("side")}
            </div>
          </main>
          <StatusBar
            space={space}
            secretary={chat.secretary}
            accounts={accounts}
            onOpenSettings={() => setSettings("accounts")}
          />
          {settings && (
            <Settings
              first={settings}
              space={space}
              accounts={accounts}
              onRename={(title) => setSpace({ ...space, title })}
              tracing={tracing}
              onTrace={(on) => {
                inputSettings.trace.clear();
                inputSettings.trace.enabled = on;
                setTracing(on);
              }}
              onOpen={open}
              onClose={() => setSettings(undefined)}
            />
          )}
          {closing && (
            <CloseDialog
              question={closing.question}
              notify={setNotice}
              onAnswer={(close) => {
                setClosing(undefined);
                closing.answer(close);
              }}
            />
          )}
        </SettingsContext>
      </WorkContext>
    </AccountContext>
  );
}
