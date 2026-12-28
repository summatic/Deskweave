import {
  type DockviewApi,
  type DockviewGroupPanel,
  DockviewReact,
  type IDockviewHeaderActionsProps,
  type IDockviewPanelHeaderProps,
  type IDockviewPanelProps,
  type SerializedDockview,
  themeDark,
} from "dockview-react";
import {
  createContext,
  type MouseEvent,
  type Ref,
  useCallback,
  useContext,
  useEffect,
  useImperativeHandle,
  useMemo,
  useRef,
  useState,
} from "react";
import { useWaiting } from "./feedback/use-waiting.ts";
import {
  CloseIcon,
  ExpandIcon,
  HideBelowIcon,
  HideRightIcon,
  MoreIcon,
  PlusIcon,
  ShrinkIcon,
} from "./icons.tsx";
import { newId } from "./ids.ts";
import type { PaneState, Zone, ZoneName } from "./layout.ts";
import type { CloseQuestion, PaneAction, SpaceInfo } from "./pane.ts";
import { PaneIcon, PaneMenu } from "./pane-menu.tsx";
import { below, ContextMenu, type Point } from "./popover.tsx";
import { PANES } from "./registry.ts";
import { keysOf, withKeys } from "./shortcuts.ts";
import { StateMark } from "./state.tsx";
import { type State, STATE_NAMES } from "./states.ts";
import { useUnreadTerminals } from "./terminal-output.ts";
import { itemOf, type WorkItem } from "./work/items.ts";

/** The menu of a tab. `id` is the panel's. */
interface OpenMenu {
  id: string;
  at: Point;
}

interface Services {
  name: ZoneName;
  space: SpaceInfo;
  /** False while the zone is hidden. Its panes stay, so that terminals can tell that they have new output. */
  shown: boolean;
  /** Whether the zone takes the place of the conversation. */
  large: boolean;
  onLarge(large: boolean): void;
  onHide(): void;
  notify(message: string): void;
  open(kind: string, params?: object): void;
  /** Resolves to whether the pane may be closed. */
  ask(question: CloseQuestion): Promise<boolean>;
  onMenu(menu: OpenMenu): void;
  setActions(id: string, actions: PaneAction[]): void;
}

/** What the keys do with the tabs of a zone. */
export interface ZoneTabs {
  close(): void;
  step(by: 1 | -1): void;
  /** Opens a terminal beside the tab in front. */
  split(direction: "right" | "below"): void;
}

interface WorkbenchProps extends Omit<Services, "onMenu" | "setActions"> {
  ref?: Ref<ZoneTabs>;
  /** The work list, whose names and states the tabs share. */
  items: WorkItem[];
  zone: Pick<Zone, "panes" | "queue">;
  onChange(panes: SerializedDockview | null): void;
  onOpened(panes: PaneState[]): void;
  /** The user closed the last pane. */
  onEmpty(): void;
}

const Services = createContext<Services | null>(null);
/** Apart from the rest, because the list is another one every few seconds and only tabs read it. */
const Items = createContext<WorkItem[]>([]);

const stateOf = (panel: { params?: object }) => panel.params as PaneState;
/** Now, and not at the last render. The panel's own `getParameters` holds only its last change. */
const latest = (api: DockviewApi, id: string) => stateOf(api.getPanel(id)!);

function addPane(api: DockviewApi, { kind, params }: PaneState, group = api.activeGroup ?? api.groups[0]) {
  api.addPanel<PaneState>({
    id: newId(),
    component: "pane",
    title: PANES.get(kind)?.title ?? kind,
    params: { kind, params },
    position: group ? { referenceGroup: group } : undefined,
  });
}

/** Whether `pane` is the one to use for what is asked. Terminals are the only kind that a new request always adds. */
function fits(pane: PaneState, { kind, params }: PaneState): boolean {
  if (pane.kind !== kind) return false;
  const key = PANES.get(kind)?.key;
  const wanted = key && (params as Record<string, unknown>)[key];
  if (wanted === undefined) return kind !== "terminal";
  return (pane.params as Record<string, unknown>)[key!] === wanted;
}

function openPane(api: DockviewApi, wanted: PaneState, group?: DockviewGroupPanel) {
  const panel = api.panels.find((panel) => fits(stateOf(panel), wanted));
  if (!panel) return addPane(api, wanted, group);
  panel.api.updateParameters({ params: { ...stateOf(panel).params, ...wanted.params } });
  panel.api.setActive();
}

function PaneHost({ api, containerApi, params: { kind, params } }: IDockviewPanelProps<PaneState>) {
  const { space, shown, notify, open, setActions } = useContext(Services)!;
  const [visible, setVisible] = useState(api.isVisible);
  const [active, setActive] = useState(api.isActive);

  useEffect(() => {
    const update = () => setVisible(api.isVisible);
    update();
    const listeners = [
      api.onDidVisibilityChange(update),
      api.onDidGroupChange(update),
      api.onDidActiveChange((event) => setActive(event.isActive)),
    ];
    return () => listeners.forEach((listener) => listener.dispose());
  }, [api]);

  // The same functions on every render, so that panes can list them as effect dependencies.
  const actions = useMemo(
    () => ({
      setParams: (change: object) =>
        api.updateParameters({ params: { ...latest(containerApi, api.id).params, ...change } }),
      setTitle: (title: string) => api.setTitle(title),
      setActions: (actions: PaneAction[]) => setActions(api.id, actions),
    }),
    [api, containerApi, setActions],
  );

  const pane = PANES.get(kind);
  if (!pane) return <p className="empty">이 버전에 없는 창입니다: {kind}</p>;
  return (
    <pane.component
      space={space}
      visible={visible && shown}
      active={active && shown}
      params={params}
      notify={notify}
      open={open}
      {...actions}
    />
  );
}

/** Asks first if something still runs in it. Resolves to whether the tab is gone. */
async function closePane(api: DockviewApi, id: string, { ask, notify }: Pick<Services, "ask" | "notify">): Promise<boolean> {
  const { kind, params } = latest(api, id);
  try {
    const question = await PANES.get(kind)?.beforeClose?.(params);
    if (question && !(await ask(question))) return false;
    api.getPanel(id)?.api.close();
    return true;
  } catch (error) {
    notify(String(error));
    return false;
  }
}

function Tab({ api, containerApi, tabLocation }: IDockviewPanelHeaderProps<PaneState>) {
  const services = useContext(Services)!;
  const items = useContext(Items);
  const element = useRef<HTMLDivElement>(null);
  const [title, setTitle] = useState(api.title);
  const pane = latest(containerApi, api.id);
  const item = itemOf(pane, items);
  // In the list, a terminal is called by what runs in it.
  const name = (pane.kind === "terminal" && item?.title) || title;
  const inList = tabLocation === "headerOverflow";

  useEffect(() => {
    // The pane may have named itself before this listened.
    setTitle(api.title);
    const listener = api.onDidTitleChange((event) => setTitle(event.title));
    return () => listener.dispose();
  }, [api]);

  // A name that came later, or a narrower group, may have pushed the front tab out of sight.
  useEffect(() => {
    if (inList) return;
    const show = () => {
      if (api.isVisible) element.current?.scrollIntoView({ block: "nearest", inline: "nearest" });
    };
    show();
    const strip = new ResizeObserver(show);
    strip.observe(element.current!.closest(".dv-tabs-container")!);
    return () => strip.disconnect();
  }, [api, name, inList]);

  const close = () => closePane(containerApi, api.id, services);
  const onContextMenu = (event: MouseEvent) => {
    event.preventDefault();
    if (!inList) services.onMenu({ id: api.id, at: { x: event.clientX, y: event.clientY } });
  };
  const about = [name, name !== title && title, item?.state && STATE_NAMES[item.state]].filter(Boolean).join(" · ");
  return (
    <div
      ref={element}
      className="tab"
      title={about}
      onContextMenu={onContextMenu}
      onDoubleClick={(event) => {
        if (!inList && !(event.target as Element).closest("button")) services.onLarge(!services.large);
      }}
      onAuxClick={(event) => {
        if (event.button === 1) close();
      }}
    >
      <PaneIcon kind={pane.kind} />
      <span className="tab-title">{name}</span>
      <span className="tab-end">
        <TabMark pane={pane} state={item?.state} />
        <button className="quiet" aria-label={`${name} 닫기`} title={withKeys("닫기", "close")} onClick={close}>
          <CloseIcon />
        </button>
      </span>
    </div>
  );
}

/** What the user should know about a tab that is not in front. */
function TabMark({ pane: { kind, params }, state }: { pane: PaneState; state?: State | null }) {
  const { count } = useWaiting();
  const unread = useUnreadTerminals();
  if (kind === "feedback") return count > 0 && <span className="count">{count}</span>;
  // What has ended well needs no look.
  if (state === "feedback" || state === "running" || state === "failed") return <StateMark state={state} />;
  const { terminal } = params as { terminal?: string };
  if (kind !== "terminal" || terminal === undefined || !unread.has(terminal)) return null;
  return <span className="unread" role="img" aria-label="새 출력" title="새 출력" />;
}

/** Comes after the last tab, and opens another one there. */
function AddTab({ containerApi, group }: IDockviewHeaderActionsProps) {
  const { name } = useContext(Services)!;
  const [menu, setMenu] = useState<Point>();
  return (
    <div className="group-actions">
      <button
        className="quiet"
        aria-expanded={menu !== undefined}
        aria-label="탭 추가"
        title="탭 추가"
        onClick={({ currentTarget }) => setMenu(below(currentTarget))}
      >
        <PlusIcon />
      </button>
      {menu && (
        <ContextMenu at={menu} onClose={() => setMenu(undefined)}>
          <PaneMenu
            zone={name}
            onOpen={(kind) => {
              setMenu(undefined);
              openPane(containerApi, { kind, params: {} }, group);
            }}
          />
        </ContextMenu>
      )}
    </div>
  );
}

function splitOff(api: DockviewApi, group: DockviewGroupPanel, direction: "right" | "below") {
  addPane(api, { kind: "terminal", params: {} }, api.addGroup({ referenceGroup: group, direction }) as DockviewGroupPanel);
}

function GroupActions({ containerApi, group, activePanel }: IDockviewHeaderActionsProps) {
  const { name, large, onLarge, onHide, onMenu } = useContext(Services)!;
  const corner = useIsCorner(containerApi, group);
  const largeTitle = withKeys(large ? "원래 크기로" : "크게 보기", "large");
  const hideTitle = name === "work" ? withKeys("작업면 숨기기", "work") : withKeys("오른쪽 패널 숨기기", "side");
  return (
    <div className="group-actions">
      {activePanel && name === "work" && (
        <button
          className="quiet"
          title="탭 메뉴"
          aria-label="탭 메뉴"
          onClick={({ currentTarget }) => onMenu({ id: activePanel.id, at: below(currentTarget) })}
        >
          <MoreIcon />
        </button>
      )}
      {corner && (
        <>
          <button className="quiet apart" title={largeTitle} aria-label={largeTitle} onClick={() => onLarge(!large)}>
            {large ? <ShrinkIcon /> : <ExpandIcon />}
          </button>
          <button className="quiet" title={hideTitle} aria-label={hideTitle} onClick={onHide}>
            {name === "work" ? <HideBelowIcon /> : <HideRightIcon />}
          </button>
        </>
      )}
    </div>
  );
}

interface TabMenuProps {
  api: DockviewApi;
  menu: OpenMenu;
  actions: PaneAction[];
  onClose(): void;
}

function TabMenu({ api, menu, actions, onClose }: TabMenuProps) {
  const services = useContext(Services)!;
  const panel = api.getPanel(menu.id);
  if (!panel) return null;
  const others = panel.group.panels.filter(({ id }) => id !== menu.id);
  const move = (position: "right" | "bottom") => panel.api.moveTo({ group: panel.group, position });
  const closeOthers = async () => {
    // One after the other, because each may ask. Whoever cancels one wants to stop.
    for (const { id } of others) if (!(await closePane(api, id, services))) return;
  };
  const item = (label: string, run: () => void, { disabled = false, keys = "", title = "" } = {}) => (
    <button
      key={label}
      className="menu-item"
      disabled={disabled}
      title={title || undefined}
      onClick={() => {
        onClose();
        run();
      }}
    >
      {label}
      {keys && <kbd>{keys}</kbd>}
    </button>
  );
  return (
    <ContextMenu at={menu.at} onClose={onClose}>
      {actions.map(({ label, title, run }) => item(label, run, { title }))}
      {actions.length > 0 && <hr />}
      {stateOf(panel).kind === "terminal" && (
        <>
          {item("오른쪽에 새 터미널", () => splitOff(api, panel.group, "right"), { keys: keysOf("right") })}
          {item("아래에 새 터미널", () => splitOff(api, panel.group, "below"), { keys: keysOf("below") })}
          <hr />
        </>
      )}
      {item("오른쪽에 나란히 두기", () => move("right"), { disabled: others.length === 0 })}
      {item("아래에 나란히 두기", () => move("bottom"), { disabled: others.length === 0 })}
      <hr />
      {item("다른 탭 모두 닫기", closeOthers, { disabled: others.length === 0 })}
      {item("닫기", () => closePane(api, menu.id, services), { keys: keysOf("close") })}
    </ContextMenu>
  );
}

/** Whether the group is the one at the upper right, which carries the buttons of the whole zone. */
function useIsCorner(api: DockviewApi, group: DockviewGroupPanel): boolean {
  const [corner, setCorner] = useState(false);
  useEffect(() => {
    const update = () => {
      const place = (other: { element: HTMLElement }) => other.element.getBoundingClientRect();
      const own = place(group);
      setCorner(api.groups.every((other) => place(other).top > own.top || (place(other).top === own.top && place(other).left <= own.left)));
    };
    update();
    const listener = api.onDidLayoutChange(update);
    return () => listener.dispose();
  }, [api, group]);
  return corner;
}

const components = { pane: PaneHost };
const Empty = () => null;

/** The panes of one zone of the window. */
export function WorkbenchView({ ref, items, zone, onChange, onOpened, onEmpty, ...services }: WorkbenchProps) {
  const [api, setApi] = useState<DockviewApi>();
  const { name, space, shown, large, onLarge, onHide, notify, open, ask } = services;
  const [menu, setMenu] = useState<OpenMenu>();
  // Read when a menu opens, so nothing has to be drawn again when they change.
  const actions = useRef(new Map<string, PaneAction[]>());
  const setActions = useCallback((id: string, list: PaneAction[]) => void actions.current.set(id, list), []);

  useImperativeHandle(
    ref,
    () => ({
      close() {
        if (api?.activePanel) closePane(api, api.activePanel.id, { ask, notify });
      },
      step(by) {
        const panels = api?.groups.flatMap((group) => group.panels) ?? [];
        const now = panels.findIndex(({ id }) => id === api?.activePanel?.id);
        panels.at((now + by) % panels.length)?.api.setActive();
      },
      split(direction) {
        if (api?.activeGroup) splitOff(api, api.activeGroup, direction);
      },
    }),
    [api, ask, notify],
  );

  // An effect and not dockview's onReady, so that listeners are gone before dockview is taken down.
  useEffect(() => {
    if (!api) return;
    try {
      if (zone.panes) api.fromJSON(zone.panes);
    } catch (error) {
      notify(`저장된 배치를 열지 못했습니다. 실행 중인 터미널은 왼쪽 작업 목록에 있습니다. ${error}`);
      api.clear();
    }
    const listeners = [
      api.onDidLayoutChange(() => onChange(api.panels.length > 0 ? api.toJSON() : null)),
      api.onDidRemovePanel(({ id }) => {
        actions.current.delete(id);
        if (api.panels.length === 0) onEmpty();
      }),
    ];
    return () => listeners.forEach((listener) => listener.dispose());
  }, [api]);

  useEffect(() => {
    if (!api || zone.queue.length === 0) return;
    zone.queue.forEach((pane) => openPane(api, pane));
    // Dockview reports the change a moment later. A hidden zone with neither panes nor a queue is
    // taken off the screen, so until then it would lose what was just opened.
    onChange(api.toJSON());
    onOpened(zone.queue);
  }, [api, zone.queue]);

  const provided = useMemo(
    () => ({ name, space, shown, large, onLarge, onHide, notify, open, ask, onMenu: setMenu, setActions }),
    [name, space, shown, large, onLarge, onHide, notify, open, ask, setActions],
  );
  return (
    <Services value={provided}>
      <Items value={items}>
        <DockviewReact
          theme={themeDark}
          components={components}
          defaultTabComponent={Tab}
          watermarkComponent={Empty}
          leftHeaderActionsComponent={AddTab}
          rightHeaderActionsComponent={GroupActions}
          // WebKit's native drag and drop would also accept files and text from other apps.
          dndStrategy="pointer"
          disableFloatingGroups
          onReady={(event) => setApi(event.api)}
        />
      </Items>
      {api && menu && (
        <TabMenu api={api} menu={menu} actions={actions.current.get(menu.id) ?? []} onClose={() => setMenu(undefined)} />
      )}
    </Services>
  );
}
