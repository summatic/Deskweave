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
import { PlusIcon, SplitBelowIcon, SplitRightIcon } from "./icons.tsx";
import { newId } from "./ids.ts";
import type { PaneState, Zone } from "./layout.ts";
import type { CloseQuestion, SpaceInfo } from "./pane.ts";
import { PANES } from "./registry.ts";

interface Services {
  space: SpaceInfo;
  /** False while the zone is folded. Its panes stay, so that terminals can tell that they have new output. */
  shown: boolean;
  notify(message: string): void;
  open(kind: string, params?: object): void;
  /** Resolves to whether the pane may be closed. */
  ask(question: CloseQuestion): Promise<boolean>;
}

interface WorkbenchProps extends Services {
  zone: Pick<Zone, "panes" | "queue">;
  /** Whether new terminals can be opened next to the others. */
  splits: boolean;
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

function openPane(api: DockviewApi, wanted: PaneState) {
  const panel = api.panels.find((panel) => fits(stateOf(panel), wanted));
  if (!panel) return addPane(api, wanted);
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
  return <DockviewDefaultTab {...props} closeActionOverride={close} />;
}

function TerminalActions({ containerApi, group }: IDockviewHeaderActionsProps) {
  const terminal = { kind: "terminal", params: {} };
  const split = (direction: "right" | "below") =>
    addPane(containerApi, terminal, containerApi.addGroup({ referenceGroup: group, direction }) as DockviewGroupPanel);
  return (
    <div className="group-actions">
      <button title="새 터미널 탭" onClick={() => addPane(containerApi, terminal, group)}>
        <PlusIcon />
      </button>
      <button title="오른쪽에 새 터미널" onClick={() => split("right")}>
        <SplitRightIcon />
      </button>
      <button title="아래에 새 터미널" onClick={() => split("below")}>
        <SplitBelowIcon />
      </button>
    </div>
  );
}

const components = { pane: PaneHost };
const Empty = () => null;

/** The panes of one zone of the window. */
export function WorkbenchView({ zone, splits, onChange, onOpened, onEmpty, ...services }: WorkbenchProps) {
  const [api, setApi] = useState<DockviewApi>();
  const { space, shown, notify, open, ask } = services;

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
    // Dockview reports the change a moment later. A folded zone with neither panes nor a queue is
    // taken off the screen, so until then it would lose what was just opened.
    onChange(api.toJSON());
    onOpened(zone.queue);
  }, [api, zone.queue]);

  const provided = useMemo(() => ({ space, shown, notify, open, ask }), [space, shown, notify, open, ask]);
  return (
    <Services value={provided}>
      <DockviewReact
        theme={themeDark}
        components={components}
        defaultTabComponent={Tab}
        watermarkComponent={Empty}
        rightHeaderActionsComponent={splits ? TerminalActions : undefined}
        // WebKit's native drag and drop would also accept files and text from other apps.
        dndStrategy="pointer"
        disableFloatingGroups
        onReady={(event) => setApi(event.api)}
      />
    </Services>
  );
}
