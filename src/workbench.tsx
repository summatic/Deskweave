import {
  type DockviewApi,
  DockviewDefaultTab,
  type DockviewGroupPanel,
  DockviewReact,
  type IDockviewHeaderActionsProps,
  type IDockviewPanelHeaderProps,
  type IDockviewPanelProps,
  type SerializedDockview,
  themeDark,
} from "dockview-react";
import { createContext, useContext, useEffect, useMemo, useState } from "react";
import { useWaiting } from "./feedback/use-waiting.ts";
import { CloseIcon, ExpandIcon, PlusIcon, ShrinkIcon, SplitBelowIcon, SplitRightIcon } from "./icons.tsx";
import { newId } from "./ids.ts";
import { type PaneState, SIDE_KINDS, type Zone, type ZoneName, zoneOf } from "./layout.ts";
import type { CloseQuestion, SpaceInfo } from "./pane.ts";
import { Popover } from "./popover.tsx";
import { PANES } from "./registry.ts";
import { StateMark } from "./state.tsx";
import { useUnreadTerminals } from "./terminal-output.ts";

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
}

interface WorkbenchProps extends Services {
  zone: Pick<Zone, "panes" | "queue">;
  onChange(panes: SerializedDockview | null): void;
  onOpened(panes: PaneState[]): void;
  /** The user closed the last pane. */
  onEmpty(): void;
}

const Services = createContext<Services | null>(null);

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
  const { space, shown, notify, open } = useContext(Services)!;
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
    }),
    [api, containerApi],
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

function Tab(props: IDockviewPanelHeaderProps<PaneState>) {
  const { ask, notify } = useContext(Services)!;
  const close = async () => {
    const { kind, params } = latest(props.containerApi, props.api.id);
    try {
      const question = await PANES.get(kind)?.beforeClose?.(params);
      if (!question || (await ask(question))) props.api.close();
    } catch (error) {
      notify(String(error));
    }
  };
  return (
    <div className="tab">
      <TabMark {...latest(props.containerApi, props.api.id)} />
      <DockviewDefaultTab {...props} closeActionOverride={close} />
    </div>
  );
}

/** What the user should know about a tab that is not in front. */
function TabMark({ kind, params }: PaneState) {
  const { questions, count } = useWaiting();
  const unread = useUnreadTerminals();
  if (kind === "feedback") return count > 0 && <span className="count">{count}</span>;
  if (kind !== "terminal") return null;
  const { terminal } = params as { terminal?: string };
  if (questions.some(({ open }) => open.kind === "terminal" && open.params.terminal === terminal)) {
    return <StateMark state="feedback" />;
  }
  return terminal !== undefined && unread.has(terminal) && <span className="unread" role="img" aria-label="새 출력" title="새 출력" />;
}

/** Comes after the last tab, and opens another one there. */
function AddTab({ containerApi, group }: IDockviewHeaderActionsProps) {
  const { name } = useContext(Services)!;
  const kinds =
    name === "side"
      ? SIDE_KINDS
      : [...PANES].filter(([kind, pane]) => pane.listed !== false && zoneOf(kind) === "work").map(([kind]) => kind);
  return (
    <div className="group-actions">
      <Popover label={<PlusIcon />} title="탭 추가">
        {(close) =>
          kinds.map((kind) => (
            <button
              key={kind}
              onClick={() => {
                close();
                openPane(containerApi, { kind, params: {} }, group);
              }}
            >
              {kind === "terminal" ? "새 터미널" : PANES.get(kind)?.title}
            </button>
          ))
        }
      </Popover>
    </div>
  );
}

function GroupActions({ containerApi, group, activePanel }: IDockviewHeaderActionsProps) {
  const { name, large, onLarge, onHide } = useContext(Services)!;
  const corner = useIsCorner(containerApi, group);
  const terminal = { kind: "terminal", params: {} };
  const split = (direction: "right" | "below") =>
    addPane(containerApi, terminal, containerApi.addGroup({ referenceGroup: group, direction }) as DockviewGroupPanel);
  const [largeTitle, hideTitle] = [large ? "원래 크기로" : "크게 보기", name === "work" ? "작업면 숨기기" : "오른쪽 패널 숨기기"];
  return (
    <div className="group-actions">
      {activePanel && stateOf(activePanel).kind === "terminal" && (
        <>
          <button className="quiet" title="오른쪽에 새 터미널" onClick={() => split("right")}>
            <SplitRightIcon />
          </button>
          <button className="quiet" title="아래에 새 터미널" onClick={() => split("below")}>
            <SplitBelowIcon />
          </button>
        </>
      )}
      {corner && (
        <>
          <button className="quiet" title={largeTitle} aria-label={largeTitle} onClick={() => onLarge(!large)}>
            {large ? <ShrinkIcon /> : <ExpandIcon />}
          </button>
          <button className="quiet" title={hideTitle} aria-label={hideTitle} onClick={onHide}>
            <CloseIcon />
          </button>
        </>
      )}
    </div>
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
export function WorkbenchView({ zone, onChange, onOpened, onEmpty, ...services }: WorkbenchProps) {
  const [api, setApi] = useState<DockviewApi>();
  const { name, space, shown, large, onLarge, onHide, notify, open, ask } = services;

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
      api.onDidRemovePanel(() => {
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
    () => ({ name, space, shown, large, onLarge, onHide, notify, open, ask }),
    [name, space, shown, large, onLarge, onHide, notify, open, ask],
  );
  return (
    <Services value={provided}>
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
    </Services>
  );
}
