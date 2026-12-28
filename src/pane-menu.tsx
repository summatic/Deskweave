import type { ComponentType } from "react";
import {
  AgentIcon,
  BookIcon,
  BranchIcon,
  BrowserIcon,
  CalendarIcon,
  ChangesIcon,
  ChannelIcon,
  CheckIcon,
  DocumentIcon,
  FolderIcon,
  HistoryIcon,
  PhoneIcon,
  SessionIcon,
  WorkflowIcon,
} from "./icons.tsx";
import { SIDE_KINDS, type ZoneName } from "./layout.ts";
import { PANES } from "./registry.ts";
import { keysOf } from "./shortcuts.ts";

const ICONS: Record<string, ComponentType> = {
  agents: AgentIcon,
  artifacts: DocumentIcon,
  chat: AgentIcon,
  bot: AgentIcon,
  brain: BookIcon,
  browser: BrowserIcon,
  changes: ChangesIcon,
  device: PhoneIcon,
  drive: FolderIcon,
  feedback: CheckIcon,
  github: BranchIcon,
  kakao: ChannelIcon,
  machine: SessionIcon,
  manage: AgentIcon,
  records: HistoryIcon,
  schedules: CalendarIcon,
  slack: ChannelIcon,
  "task-changes": ChangesIcon,
  "task-result": DocumentIcon,
  terminal: SessionIcon,
  workflows: WorkflowIcon,
};

export function PaneIcon({ kind }: { kind: string }) {
  const Icon = ICONS[kind] ?? DocumentIcon;
  return <Icon />;
}

/** What reaches outside the window. The left menu lists them in a part of their own. */
export const CONNECTIONS: readonly string[] = ["slack", "kakao", "github", "drive", "browser", "device", "machine"];

/** By what the user wants to do. The most used come first. */
const GROUPS: [title: string, kinds: readonly string[]][] = [
  ["일 시작하기", ["terminal", "workflows", "agents"]],
  ["살펴보기", ["changes", "schedules", "records", "manage"]],
  ["연결", CONNECTIONS],
  ["오른쪽 패널", SIDE_KINDS],
];

interface PaneMenuProps {
  /** Only what opens in this zone. Without one, what has no place in the left menu or a tab at the right already. */
  zone?: ZoneName;
  onOpen(kind: string): void;
}

/** What can be opened, for the inside of a menu. */
export function PaneMenu({ zone, onOpen }: PaneMenuProps) {
  const grouped = new Set(GROUPS.flatMap(([, kinds]) => kinds));
  const rest = [...PANES].filter(([kind, pane]) => pane.listed !== false && !grouped.has(kind)).map(([kind]) => kind);
  const groups = [...GROUPS, ["그 밖에", rest] as const].filter(
    ([, kinds]) =>
      kinds.length > 0 && (kinds === SIDE_KINDS) === (zone === "side") && (zone !== undefined || kinds !== CONNECTIONS),
  );
  return groups.map(([title, kinds]) => (
    <div key={title} className="menu-group" role="group" aria-label={title}>
      {groups.length > 1 && <span className="menu-title">{title}</span>}
      {kinds.map((kind) => (
        <button key={kind} className="menu-item" onClick={() => onOpen(kind)}>
          <PaneIcon kind={kind} />
          {kind === "terminal" ? "새 터미널" : PANES.get(kind)?.title}
          {kind === "terminal" && <kbd>{keysOf("terminal")}</kbd>}
        </button>
      ))}
    </div>
  ));
}
