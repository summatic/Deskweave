import { invoke } from "@tauri-apps/api/core";
import { useCallback, useEffect, useState } from "react";
import { CloseDialog } from "./close-dialog.tsx";
import { ChevronIcon, CloseIcon, ExpandIcon, Logo, SettingsIcon, SessionIcon, ShrinkIcon } from "./icons.tsx";
import { questionsOf } from "./inbox/items.ts";
import { markSeen, startInbox, useInbox } from "./inbox/store.ts";
import { inputSettings } from "./input-settings.ts";
import {
  defaultLayout,
  type Layout,
  loadLayout,
  opened,
  panesOf,
  saveLayout,
  showFeedback,
  type Side,
  type Zone,
  type ZoneName,
} from "./layout.ts";
import type { CloseQuestion, SpaceInfo } from "./pane.ts";
import { Resizer } from "./resizer.tsx";
import { Chat } from "./secretary/Chat.tsx";
import { tasksToReview } from "./secretary/model.ts";
import { startChat, useChat } from "./secretary/store.ts";
import { sendsToReview } from "./slack/model.ts";
import { Settings } from "./settings.tsx";
import { SidePanel } from "./side/SidePanel.tsx";
import { StateMark } from "./state.tsx";
import { StatusBar } from "./status-bar.tsx";
import { useUnreadTerminals } from "./terminal-output.ts";
import { useAccounts } from "./use-accounts.ts";
import { failedRuns, isAbout, workItems } from "./work/items.ts";
import { loadListing, useListing } from "./work/listing.ts";
import { useWork } from "./work/use-work.ts";
import { WorkMenu } from "./work/WorkMenu.tsx";
import { WorkbenchView } from "./workbench.tsx";

const SAVE_DELAY_MS = 200;
const LEAST_SIZE = 140;
const LEAST_WIDTH = 260;

export function App() {
  const [space, setSpace] = useState<SpaceInfo>();
  const [layout, setLayout] = useState<Layout>();
  const [notice, setNotice] = useState("");
  const [tracing, setTracing] = useState(false);
  const [settingsOpen, setSettingsOpen] = useState(false);
  /** Whether the work area takes the place of the conversation. */
  const [large, setLarge] = useState(false);
  const [closing, setClosing] = useState<{ question: CloseQuestion; answer(close: boolean): void }>();
  const accounts = useAccounts();
  const work = useWork();
  const inbox = useInbox();
  const chat = useChat();
  const listing = useListing();
  const unread = useUnreadTerminals();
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
  const toggleTerminal = useCallback(
    () =>
      change((layout) => {
        const { terminal } = layout;
        // Opening an empty panel would show nothing to type in.
        if (!terminal.open && panesOf(terminal).length === 0) return opened(layout, "terminal");
        return { ...layout, terminal: { ...terminal, open: !terminal.open } };
      }),
    [change],
  );

  useEffect(() => {
    const onKey = (event: KeyboardEvent) => {
      if (!event.metaKey || event.ctrlKey || event.altKey || event.shiftKey) return;
      if (event.key === ",") setSettingsOpen(true);
      else if (event.code === "KeyJ") toggleTerminal();
      else return;
      event.preventDefault();
    };
    window.addEventListener("keydown", onKey);
    return () => window.removeEventListener("keydown", onKey);
  }, [toggleTerminal]);

  useEffect(
    () =>
      startInbox(({ open: { kind, params }, turn }) => {
        if (kind !== "task" && kind !== "send") open(kind, params);
        // The conversation, which is always there, shows what has ended.
        else if (turn === "answer") change(showFeedback);
      }),
    [change, open],
  );
  useEffect(startChat, []);

  if (!space || !layout) return <div className="notice">{notice}</div>;

  const questions = questionsOf(inbox.items);
  const reviews = tasksToReview(chat.tasks);
  const sends = sendsToReview(chat.sends);
  const waiting = questions.length + reviews.length + sends.length;
  const changeSide = ({ size = layout.side.size, ...next }: Partial<Side>) => {
    const most = Math.round(window.innerWidth * 0.5);
    change(({ side, ...layout }) => ({
      ...layout,
      side: { ...side, ...next, size: Math.min(most, Math.max(LEAST_WIDTH, size)) },
    }));
  };
  const resize = (name: ZoneName) => (size: number) => {
    const most = Math.round(window.innerHeight * 0.7);
    changeZone(name, () => ({ size: Math.min(most, Math.max(LEAST_SIZE, size)) }));
  };
  const zoneProps = (name: ZoneName) => ({
    zone: layout[name],
    space,
    shown: layout[name].open,
    notify: setNotice,
    open,
    ask,
    onChange: (panes: Zone["panes"]) => changeZone(name, () => ({ panes })),
    onOpened: (done: Zone["queue"]) => changeZone(name, ({ queue }) => ({ queue: queue.filter((pane) => !done.includes(pane)) })),
    onEmpty: () => changeZone(name, () => ({ open: false })),
  });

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
        <button aria-pressed={layout.work.open} onClick={() => changeZone("work", ({ open }) => ({ open: !open }))}>
          작업면
        </button>
        <button aria-pressed={layout.side.open} title="피드백, Artifacts, Second brain" onClick={() => changeSide({ open: !layout.side.open })}>
          모아보기 {waiting > 0 && <span className="count">{waiting}</span>}
        </button>
        <button aria-label="환경설정" title="환경설정 (⌘,)" onClick={() => setSettingsOpen(true)}>
          <SettingsIcon />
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
        <WorkMenu
          secretary={chat.secretary}
          work={work}
          items={workItems({ ...work, tasks: chat.tasks, agents: inbox.items, listing })}
          onOpen={open}
          onSecretary={() => {
            setLarge(false);
            document.querySelector<HTMLElement>(".composer textarea")?.focus();
          }}
          onRemoved={(item) => {
            work.refresh();
            inbox.items.filter((news) => isAbout(news, item)).forEach(markSeen);
          }}
          notify={setNotice}
        />
        <div className={layout.work.open && large ? "stage large" : "stage"}>
          <Chat
            waiting={waiting}
            failed={failedRuns(inbox.items, inbox.seen, work.missions)}
            onOpen={open}
            onFeedback={() => change(showFeedback)}
            notify={setNotice}
          />
          {layout.side.open && (
            <SidePanel
              side={layout.side}
              questions={questions}
              tasks={chat.tasks}
              reviews={reviews}
              sends={sends}
              artifacts={work.documents}
              brain={work.brain}
              onChange={changeSide}
              onOpen={open}
            />
          )}
          {layout.work.open && (
            <section className="drawer" aria-label="작업면" style={{ height: layout.work.size }}>
              {!large && <Resizer label="작업면 높이" size={layout.work.size} onResize={resize("work")} />}
              <div className="zone-bar">
                <strong>작업면</strong>
                <span className="spacer" />
                <button title={large ? "원래 크기로" : "크게 보기"} aria-label={large ? "원래 크기로" : "크게 보기"} onClick={() => setLarge(!large)}>
                  {large ? <ShrinkIcon /> : <ExpandIcon />}
                </button>
                <button title="작업면 닫기" aria-label="작업면 닫기" onClick={() => changeZone("work", () => ({ open: false }))}>
                  <CloseIcon />
                </button>
              </div>
              <div className="workbench">
                {panesOf(layout.work).length === 0 && (
                  <p className="empty">왼쪽 작업 목록에서 작업을 고르거나, + 단추로 새로 여세요.</p>
                )}
                <WorkbenchView {...zoneProps("work")} splits={false} />
              </div>
            </section>
          )}
        </div>
      </main>
      <TerminalPanel
        open={layout.terminal.open}
        size={layout.terminal.size}
        waiting={questions.filter((item) => item.open.kind === "terminal").length}
        unread={unread.size > 0}
        onToggle={toggleTerminal}
        onResize={resize("terminal")}
      >
        {(layout.terminal.open || panesOf(layout.terminal).length > 0) && (
          <WorkbenchView {...zoneProps("terminal")} splits />
        )}
      </TerminalPanel>
      <StatusBar
        space={space}
        secretary={chat.secretary}
        waiting={waiting}
        accounts={accounts}
        onFeedback={() => change(showFeedback)}
        onOpenSettings={() => setSettingsOpen(true)}
      />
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
    </>
  );
}

interface TerminalPanelProps {
  open: boolean;
  size: number;
  /** How many agents in terminals wait for an answer. */
  waiting: number;
  unread: boolean;
  onToggle(): void;
  onResize(size: number): void;
  children: React.ReactNode;
}

/** Stays folded until the user opens it. Its terminals keep their size then, so nothing in them is redrawn. */
function TerminalPanel({ open, size, waiting, unread, onToggle, onResize, children }: TerminalPanelProps) {
  return (
    <section className="terminal-panel" aria-label="터미널">
      {open && <Resizer label="터미널 높이" size={size} onResize={onResize} />}
      <button className="zone-bar" aria-expanded={open} title="터미널 열고 접기 (⌘J)" onClick={onToggle}>
        <SessionIcon />
        <strong>터미널</strong>
        {waiting > 0 && (
          <span className="state" data-state="feedback">
            <StateMark state="feedback" /> 피드백 대기 {waiting}
          </span>
        )}
        {!open && unread && <span>새 출력</span>}
        <span className="spacer" />
        <ChevronIcon />
      </button>
      <div className="terminal-fold" data-open={open} inert={!open}>
        <div className="workbench" style={{ height: `min(${size}px, 60vh)` }}>
          {children}
        </div>
      </div>
    </section>
  );
}
