import {
  type DockviewApi,
  type DockviewGroupPanel,
  DockviewReact,
  type IDockviewHeaderActionsProps,
  type IDockviewPanelProps,
  type SerializedDockview,
  themeDark,
} from "dockview-react";
import { createContext, useContext, useEffect, useRef, useState } from "react";
import { newId, type PaneState, type Profile } from "./layout.ts";
import type { SpaceInfo } from "./pane.ts";
import { PANES } from "./registry.ts";

const SIDE = "side";
const SIDE_WIDTH = 380;

export interface Workbench {
  open(kind: string, params?: object): void;
  toggleSide(): void;
}

interface WorkbenchProps {
  space: SpaceInfo;
  profile: Profile;
  notify(message: string): void;
  onChange(panes: SerializedDockview): void;
  onReady(workbench: Workbench): void;
}

const Services = createContext<Pick<WorkbenchProps, "space" | "notify"> | null>(null);

function isSide(group: DockviewGroupPanel): boolean {
  return group.api.location.type === "edge";
}

function openPane(api: DockviewApi, kind: string, params: object = {}, group?: DockviewGroupPanel) {
  const pane = PANES.get(kind);
  if (!pane) throw new Error(`없는 창 종류입니다: ${kind}`);
  const main = [api.activeGroup, ...api.groups].find((group) => group && !isSide(group));
  const target = group?.id ?? (pane.area === "side" ? SIDE : main?.id);
  api.addPanel<PaneState>({
    id: newId(),
    component: "pane",
    title: pane.title,
    params: { kind, params },
    // Without a position, dockview would use the side group when it is the active one.
    position: target ? { referenceGroup: target } : { direction: "left" },
  });
  if (target === SIDE) api.getEdgeGroup("right")?.expand();
}

function addSide(api: DockviewApi) {
  if (api.getEdgeGroup("right")) return;
  api.addEdgeGroup("right", { id: SIDE, initialSize: SIDE_WIDTH, minimumSize: 200 });
}

function openDefaults(api: DockviewApi) {
  addSide(api);
  const side = [...PANES].filter(([, pane]) => pane.area === "side");
  for (const [kind] of side) openPane(api, kind);
  if (side.length === 0) api.getEdgeGroup("right")?.collapse();
  openPane(api, "terminal");
}

function PaneHost({ api, containerApi, params: state }: IDockviewPanelProps<PaneState>) {
  const { space, notify } = useContext(Services)!;
  const [params, setParams] = useState(state.params);
  const latest = useRef(params);
  const [visible, setVisible] = useState(api.isVisible);
  const [active, setActive] = useState(api.isActive);
  useEffect(() => {
    const listeners = [
      api.onDidVisibilityChange((event) => setVisible(event.isVisible)),
      api.onDidActiveChange((event) => setActive(event.isActive)),
    ];
    return () => listeners.forEach((listener) => listener.dispose());
  }, [api]);

  const pane = PANES.get(state.kind);
  if (!pane) return <p className="empty">이 버전에 없는 창입니다: {state.kind}</p>;
  return (
    <pane.component
      space={space}
      visible={visible}
      active={active}
      params={params}
      setParams={(change) => {
        latest.current = { ...latest.current, ...change };
        setParams(latest.current);
        api.updateParameters({ params: latest.current });
      }}
      setTitle={(title) => api.setTitle(title)}
      open={(kind, params) => openPane(containerApi, kind, params)}
      notify={notify}
    />
  );
}

function GroupActions({ containerApi, group }: IDockviewHeaderActionsProps) {
  if (isSide(group)) return null;
  const split = (direction: "right" | "below") =>
    openPane(
      containerApi,
      "terminal",
      {},
      containerApi.addGroup({ referenceGroup: group, direction }),
    );
  return (
    <div className="group-actions">
      <button title="새 터미널 탭" onClick={() => openPane(containerApi, "terminal", {}, group)}>
        ＋
      </button>
      <button title="오른쪽에 새 터미널" onClick={() => split("right")}>
        ◫
      </button>
      <button title="아래에 새 터미널" onClick={() => split("below")}>
        ⊟
      </button>
    </div>
  );
}

const components = { pane: PaneHost };
const Empty = () => <p className="empty">위쪽 '창 추가'에서 터미널이나 다른 창을 여세요.</p>;

/** The panes of one profile. Mount it with the profile's ID as its key. */
export function WorkbenchView({ space, profile, notify, onChange, onReady }: WorkbenchProps) {
  const [api, setApi] = useState<DockviewApi>();

  // An effect and not dockview's onReady, so that listeners are gone before dockview is taken down.
  useEffect(() => {
    if (!api) return;
    try {
      if (profile.panes) api.fromJSON(profile.panes);
      else openDefaults(api);
    } catch (error) {
      notify(`저장된 배치를 열지 못해 기본 배치로 엽니다: ${error}`);
      api.clear();
      openDefaults(api);
    }
    addSide(api);
    const save = () => onChange(api.toJSON());
    save();
    const listeners = [
      api.onDidLayoutChange(save),
      api.getEdgeGroup("right")!.onDidCollapsedChange(save),
      api.onDidMovePanel(({ panel }) => {
        if (isSide(panel.group)) panel.group.api.expand();
      }),
      api.onDidRemovePanel((panel) => {
        const { kind, params } = panel.params as PaneState;
        PANES.get(kind)
          ?.onClose?.(params)
          .then((message) => message && notify(message))
          .catch((error) => notify(String(error)));
      }),
    ];
    onReady({
      open: (kind, params) => openPane(api, kind, params),
      toggleSide: () => {
        const side = api.getEdgeGroup("right");
        if (side?.isCollapsed()) side.expand();
        else side?.collapse();
      },
    });
    return () => listeners.forEach((listener) => listener.dispose());
  }, [api]);

  return (
    <Services value={{ space, notify }}>
      <DockviewReact
        theme={themeDark}
        components={components}
        watermarkComponent={Empty}
        rightHeaderActionsComponent={GroupActions}
        // WebKit's native drag and drop would also accept files and text from other apps.
        dndStrategy="pointer"
        disableFloatingGroups
        onReady={(event) => setApi(event.api)}
      />
    </Services>
  );
}
