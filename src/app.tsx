import { invoke } from "@tauri-apps/api/core";
import { type CSSProperties, useCallback, useEffect, useRef, useState } from "react";
import { CloseDialog } from "./close-dialog.tsx";
import { useWaiting } from "./feedback/use-waiting.ts";
import { CloseIcon, Logo, SettingsIcon } from "./icons.tsx";
import { markSeen, startInbox, useInbox } from "./inbox/store.ts";
import { inputSettings } from "./input-settings.ts";
import {
  CHAT,
  defaultLayout,
  fillingZone,
  frontPanes,
  holderOf,
  type Layout,
  loadLayout,
  type PaneState,
  panesOf,
  type Place,
  queued,
  saveLayout,
  toggled,
  type Zone,
  type ZoneName,
  zoneFor,
  ZONES,
} from "./layout.ts";
import { LivePanes } from "./live-panes.tsx";
import type { CloseQuestion, SpaceInfo } from "./pane.ts";
import { AroundChat } from "./panes/chat.tsx";
import { PANES } from "./registry.ts";
import { Resizer } from "./resizer.tsx";
import { startChat, useChat } from "./secretary/store.ts";
import { Settings, SettingsContext, type Tab } from "./settings.tsx";
import { type Command, commandOf, withKeys } from "./shortcuts.ts";
import { StatusBar } from "./status-bar.tsx";
import { outputOf, useUnreadTerminals } from "./terminal-output.ts";
import { AccountContext, useAccounts } from "./use-accounts.ts";
import { failedRuns, isAbout, itemOf, workItems } from "./work/items.ts";
import { loadListing, useListing } from "./work/listing.ts";
import { useWork, WorkContext } from "./work/use-work.ts";
import { WorkMenu } from "./work/WorkMenu.tsx";
import { WorkbenchView, type ZoneTabs } from "./workbench.tsx";

const SAVE_DELAY_MS = 200;
const LEAST_HEIGHT = 140;
const LEAST_WIDTH = 260;
/** Of the zone that takes the room the others leave. style.css keeps it too. */
const LEAST_CENTRE = 320;

const focusComposer = () => document.querySelector<HTMLElement>(".composer textarea")?.focus();

export function App() {
  const [space, setSpace] = useState<SpaceInfo>();
  const [layout, setLayout] = useState<Layout>();
  const [notice, setNotice] = useState("");
  const [tracing, setTracing] = useState(false);
  const [settings, setSettings] = useState<Tab>();
  /** The zone that takes the place of the centre. */
  const [large, setLarge] = useState<ZoneName>();
  const [closing, setClosing] = useState<{ question: CloseQuestion; answer(close: boolean): void }>();
  const tabs = useRef<Partial<Record<ZoneName, ZoneTabs | null>>>({});
  /** The zone the user clicked or typed in last, which the keys for tabs are about. */
  const used = useRef<ZoneName>(undefined);
  /** The width each zone had when it was hidden. */
  const widths = useRef<Partial<Record<ZoneName, number>>>({});
  /** Whether the user asked for the conversation, which may have to come into view first. */
  const toComposer = useRef(false);
  const latestLayout = useRef(layout);
  latestLayout.current = layout;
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

  useEffect(() => {
    if (!toComposer.current || !layout || ZONES.some((name) => layout[name].queue.length > 0)) return;
    toComposer.current = false;
    focusComposer();
  }, [layout]);

  const change = useCallback((next: (layout: Layout) => Layout) => setLayout((layout) => layout && next(layout)), []);
  const changeZone = (name: ZoneName, next: (zone: Zone) => Partial<Zone>) =>
    change((layout) => ({ ...layout, [name]: { ...layout[name], ...next(layout[name]) } }));
  const show = useCallback(
    (name: ZoneName, pane: PaneState) => {
      used.current = name;
      // An enlarged zone covers others, and what was asked for would open unseen. The side zone stays beside the work zone.
      setLarge((large) => (large === name || (large === "work" && name === "side") ? large : undefined));
      change((layout) => queued(layout, name, pane));
    },
    [change],
  );
  const open = useCallback(
    (kind: string, params: object = {}) =>
      show(zoneFor(latestLayout.current ?? defaultLayout(), { kind, params }, PANES.get(kind)?.key), { kind, params }),
    [show],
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
    if (layout[name].open) widths.current[name] = document.querySelector(`[data-zone="${name}"]`)?.clientWidth;
    if (!layout[name].open) used.current = name;
    else if (used.current === name) {
      used.current = undefined;
      focusComposer();
    }
    change((layout) => toggled(layout, name));
  };
  const onPlace = useCallback(
    (place: Place) => change((layout) => ({ ...layout, work: { ...layout.work, place } })),
    [change],
  );
  const showFeedback = useCallback(() => open("feedback"), [open]);

  const run = (command: Command) => {
    const zone = used.current && layout?.[used.current].open ? used.current : undefined;
    if (command === "settings") setSettings("general");
    else if (command === "work" || command === "side") toggle(command);
    else if (command === "terminal") open("terminal");
    else if (command === "large") {
      const wanted = zone && zone !== "main" ? zone : layout?.work.open ? "work" : undefined;
      const covers = wanted && layout && fillingZone(layout) !== wanted;
      setLarge(large && layout?.[large].open ? undefined : covers ? wanted : undefined);
    } else if (!zone) return;
    else if (command === "close") tabs.current[zone]?.close();
    else if (command === "previous" || command === "next") tabs.current[zone]?.step(command === "next" ? 1 : -1);
    else tabs.current[zone]?.split(command);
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
        // The conversation shows what has ended.
        else if (turn === "answer") showFeedback();
      }),
    [open, showFeedback],
  );
  useEffect(startChat, []);

  if (!space || !layout) return <div className="notice">{notice}</div>;

  const items = workItems({ ...work, tasks: chat.tasks, agents: inbox.items, listing });
  const filling = fillingZone(layout);
  const covering = large && large !== filling && layout[large].open ? large : undefined;
  const inFront = ZONES.filter((name) => layout[name].open && !(covering && name !== covering && !(covering === "work" && name === "side")))
    .flatMap((name) => frontPanes(layout[name]));
  const inCentre = frontPanes(layout.main);

  const newOutput = (name: ZoneName) =>
    !layout[name].open && panesOf(layout[name]).some((pane) => unread.has(outputOf(pane) ?? ""));
  const unreadMark = <span className="unread" role="img" aria-label="새 출력" title="새 출력" />;

  const zoneView = (name: ZoneName) => {
    const zone = layout[name];
    // Hidden terminals and the conversation stay, so that they can tell that they have new output.
    if (!zone.open && !panesOf(zone).some((pane) => pane.kind === "terminal" || pane.kind === CHAT)) return null;
    const isLarge = covering === name;
    const fills = filling === name;
    const place = name === "work" ? layout.work.place : "right";
    const isBelow = place === "bottom";
    const size = name === "work" && !isBelow ? layout.work.width : zone.size;
    const resize = (size: number) => changeZone(name, () => (name === "work" && !isBelow ? { width: size } : { size }));
    /** Beside the centre, a zone takes only what the centre can give. */
    const most = () => {
      if (isBelow) return window.innerHeight * 0.7;
      const [own, centre] = [name, filling].map((zone) => document.querySelector(`[data-zone="${zone}"]`)!.clientWidth);
      return own + Math.max(0, centre - LEAST_CENTRE);
    };
    return (
      <section
        className={`zone ${name}`}
        data-zone={name}
        aria-label={{ main: "가운데", work: "작업면", side: "오른쪽 패널" }[name]}
        data-open={zone.open}
        data-large={isLarge}
        data-place={fills ? "centre" : place}
        inert={!zone.open}
        style={{ "--size": `${size}px`, "--width": `${widths.current[name] ?? size}px` } as CSSProperties}
      >
        {zone.open && !isLarge && !fills && (
          <Resizer
            edge={isBelow ? "top" : place === "left" ? "right" : "left"}
            label={name === "side" ? "오른쪽 패널 너비" : isBelow ? "작업면 높이" : "작업면 너비"}
            size={size}
            onResize={(size) => resize(Math.round(Math.min(most(), Math.max(isBelow ? LEAST_HEIGHT : LEAST_WIDTH, size))))}
            onReset={() => resize(name === "work" && !isBelow ? defaultLayout().work.width : defaultLayout()[name].size)}
          />
        )}
        <div className="workbench">
          <WorkbenchView
            ref={(handle) => void (tabs.current[name] = handle)}
            name={name}
            place={place}
            onPlace={name === "work" && !fills ? onPlace : undefined}
            items={items}
            zone={zone}
            space={space}
            shown={zone.open}
            large={isLarge}
            onLarge={fills ? undefined : (large) => setLarge(large ? name : undefined)}
            onHide={name === "main" ? undefined : () => toggle(name)}
            notify={setNotice}
            open={open}
            elsewhere={(kind) => {
              const holder = holderOf(layout, { kind, params: {} }, PANES.get(kind)?.key);
              return holder !== undefined && holder !== name;
            }}
            onMove={(pane, to) => show(to, pane)}
            ask={ask}
            onChange={(panes) => changeZone(name, () => ({ panes }))}
            onOpened={(done) => changeZone(name, ({ queue }) => ({ queue: queue.filter((pane) => !done.includes(pane)) }))}
            // Its last change may come too late, and would leave a tab that is gone or in another zone.
            onEmpty={() => changeZone(name, () => ({ open: false, panes: null }))}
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
              {newOutput("work") && unreadMark}
            </button>
            <button className="quiet" aria-pressed={layout.side.open} title={withKeys("피드백, Artifacts, Second brain", "side")} onClick={() => toggle("side")}>
              오른쪽 패널 {waiting > 0 && <span className="count">{waiting}</span>}
              {newOutput("side") && unreadMark}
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
                toComposer.current = true;
                open(CHAT);
              }}
              onRemoved={(item) => {
                work.refresh();
                inbox.items.filter((news) => isAbout(news, item)).forEach(markSeen);
              }}
              notify={setNotice}
            />
            <div
              className="stage"
              data-place={layout.work.place}
              data-filling={filling}
              data-large={covering}
              // The enlarged work zone leaves the place to write to the secretary.
              data-composer={covering === "work" && inCentre.length === 1 && inCentre[0].kind === CHAT}
              style={
                {
                  "--work-width": layout.work.open ? `calc(${layout.work.width}px + var(--gap))` : "0px",
                  "--side-width": layout.side.open ? `calc(${layout.side.size}px + var(--gap))` : "0px",
                } as CSSProperties
              }
            >
              {zoneView("main")}
              {zoneView("work")}
              {zoneView("side")}
              {!filling && (
                <p className="empty">
                  열린 패널이 없습니다. <button onClick={() => open(CHAT)}>비서 열기</button>
                </p>
              )}
            </div>
            <AroundChat
              value={{
                waiting: inFront.some(({ kind }) => kind === "feedback") ? 0 : waiting,
                failed: failedRuns(inbox.items, inbox.seen, work.missions),
              }}
            >
              <LivePanes />
            </AroundChat>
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
