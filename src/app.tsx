import { invoke } from "@tauri-apps/api/core";
import { type CSSProperties, useCallback, useEffect, useState } from "react";
import { CloseDialog } from "./close-dialog.tsx";
import { useWaiting } from "./feedback/use-waiting.ts";
import { CloseIcon, Logo, SettingsIcon } from "./icons.tsx";
import { markSeen, startInbox, useInbox } from "./inbox/store.ts";
import { inputSettings } from "./input-settings.ts";
import {
  defaultLayout,
  type Layout,
  loadLayout,
  opened,
  panesOf,
  saveLayout,
  toggled,
  type Zone,
  type ZoneName,
} from "./layout.ts";
import type { CloseQuestion, SpaceInfo } from "./pane.ts";
import { Resizer } from "./resizer.tsx";
import { Chat } from "./secretary/Chat.tsx";
import { startChat, useChat } from "./secretary/store.ts";
import { Settings, type Tab } from "./settings.tsx";
import { StatusBar } from "./status-bar.tsx";
import { useUnreadTerminals } from "./terminal-output.ts";
import { AccountContext, useAccounts } from "./use-accounts.ts";
import { failedRuns, isAbout, workItems } from "./work/items.ts";
import { loadListing, useListing } from "./work/listing.ts";
import { useWork } from "./work/use-work.ts";
import { WorkMenu } from "./work/WorkMenu.tsx";
import { WorkbenchView } from "./workbench.tsx";

const SAVE_DELAY_MS = 200;
const LEAST_HEIGHT = 140;
const LEAST_WIDTH = 260;

export function App() {
  const [space, setSpace] = useState<SpaceInfo>();
  const [layout, setLayout] = useState<Layout>();
  const [notice, setNotice] = useState("");
  const [tracing, setTracing] = useState(false);
  const [settings, setSettings] = useState<Tab>();
  /** The zone that takes the place of the conversation. */
  const [large, setLarge] = useState<ZoneName>();
  const [closing, setClosing] = useState<{ question: CloseQuestion; answer(close: boolean): void }>();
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
  const open = useCallback((kind: string, params?: object) => change((layout) => opened(layout, kind, params)), [change]);
  const ask = useCallback(
    (question: CloseQuestion) => new Promise<boolean>((answer) => setClosing({ question, answer })),
    [],
  );
  const toggle = useCallback((name: ZoneName) => change((layout) => toggled(layout, name)), [change]);
  const showFeedback = useCallback(() => open("feedback"), [open]);

  useEffect(() => {
    const onKey = (event: KeyboardEvent) => {
      if (!event.metaKey || event.ctrlKey || event.altKey || event.shiftKey) return;
      if (event.key === ",") setSettings((tab) => tab ?? "general");
      else if (event.code === "KeyJ") toggle("work");
      else return;
      event.preventDefault();
    };
    window.addEventListener("keydown", onKey);
    return () => window.removeEventListener("keydown", onKey);
  }, [toggle]);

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
          />
        )}
        <div className="workbench">
          <WorkbenchView
            name={name}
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
        <button className="quiet" aria-pressed={layout.work.open} title="작업면 열고 숨기기 (⌘J)" onClick={() => toggle("work")}>
          작업면
          {!layout.work.open && unread.size > 0 && <span className="unread" role="img" aria-label="새 출력" title="새 출력" />}
        </button>
        <button className="quiet" aria-pressed={layout.side.open} title="피드백, Artifacts, Second brain" onClick={() => toggle("side")}>
          오른쪽 패널 {waiting > 0 && <span className="count">{waiting}</span>}
        </button>
        <button className="quiet" aria-label="환경설정" title="환경설정 (⌘,)" onClick={() => setSettings("general")}>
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
          items={workItems({ ...work, tasks: chat.tasks, agents: inbox.items, listing })}
          onOpen={open}
          onSecretary={() => {
            setLarge(undefined);
            document.querySelector<HTMLElement>(".composer textarea")?.focus();
          }}
          onRemoved={(item) => {
            work.refresh();
            inbox.items.filter((news) => isAbout(news, item)).forEach(markSeen);
          }}
          notify={setNotice}
        />
        <div className="stage" data-large={large && layout[large].open ? large : undefined}>
          <Chat
            waiting={waiting}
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
        waiting={waiting}
        accounts={accounts}
        onFeedback={showFeedback}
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
    </AccountContext>
  );
}
