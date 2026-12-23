import { invoke } from "@tauri-apps/api/core";
import { type ComponentType, type MouseEvent, useState } from "react";
import { AgentIcon, ChannelIcon, DocumentIcon, HistoryIcon, MoreIcon, PlusIcon, SessionIcon, WorkflowIcon } from "../icons.tsx";
import { elapsed } from "../inbox/items.ts";
import { Popover } from "../popover.tsx";
import { PANES } from "../registry.ts";
import type { Secretary } from "../secretary/model.ts";
import { StateMark } from "../state.tsx";
import { type State, STATE_NAMES, STATES } from "../states.ts";
import { ItemMenu, RemoveDialog, RenameField } from "./ItemDialogs.tsx";
import { filterWork, type WorkItem, type WorkKind } from "./items.ts";
import { renameWork } from "./listing.ts";
import type { SlackState, Work } from "./use-work.ts";
import "./work.css";

const ICONS: Record<WorkKind, ComponentType> = {
  workflow: WorkflowIcon,
  agent: AgentIcon,
  session: SessionIcon,
  document: DocumentIcon,
};

interface WorkMenuProps {
  secretary: Secretary;
  work: Work;
  items: WorkItem[];
  onOpen(kind: string, params?: object): void;
  /** Goes to the chat. */
  onSecretary(): void;
  onRemoved(item: WorkItem): void;
  notify(message: string): void;
}

/** The bots that are always there, and everything that is or was worked on in this window. */
export function WorkMenu({ secretary, work, items, onOpen, onSecretary, onRemoved, notify }: WorkMenuProps) {
  const [state, setState] = useState<State | "">("");
  const [search, setSearch] = useState("");
  const [menu, setMenu] = useState<{ item: WorkItem; at: { x: number; y: number } }>();
  /** The key of the item whose name is being changed. */
  const [renaming, setRenaming] = useState("");
  const [removing, setRemoving] = useState<WorkItem>();
  const shown = filterWork(items, state, search);

  const rename = async (item: WorkItem, name: string | null) => {
    setRenaming("");
    if (name === null) return;
    try {
      await renameWork(item, name);
      work.refresh();
    } catch (error) {
      notify(String(error));
    }
  };

  const startEngine = async () => {
    try {
      await invoke("evoroute_start");
      work.refresh();
    } catch (error) {
      notify(String(error));
    }
  };
  return (
    <nav className="work-menu" aria-label="봇과 작업">
      <h2>봇</h2>
      <button className="work-row" onClick={onSecretary}>
        <AgentIcon />
        <span className="work-title">비서</span>
        <span className="work-meta">{secretary.ready ? (secretary.model ?? "준비됨") : "연결 안 됨"}</span>
      </button>
      <button className="work-row" onClick={() => onOpen("slack")}>
        <ChannelIcon />
        <span className="work-title">Slack</span>
        <span className="work-meta">{describeSlack(work.slack)}</span>
      </button>

      <div className="work-head">
        <h2>작업</h2>
        <Popover label={<PlusIcon />} title="새로 열기">
          {(close) =>
            [...PANES].filter(([, pane]) => pane.listed !== false).map(([kind, pane]) => (
              <button
                key={kind}
                onClick={() => {
                  close();
                  onOpen(kind);
                }}
              >
                {kind === "terminal" ? "새 터미널" : pane.title}
              </button>
            ))
          }
        </Popover>
      </div>
      <div className="work-filter">
        <input
          type="search"
          aria-label="작업 찾기"
          placeholder="작업 찾기"
          value={search}
          onChange={(event) => setSearch(event.target.value)}
        />
        <select aria-label="상태" value={state} onChange={(event) => setState(event.target.value as State | "")}>
          <option value="">모든 상태</option>
          {STATES.map((state) => (
            <option key={state} value={state}>
              {STATE_NAMES[state]}
            </option>
          ))}
        </select>
      </div>
      {work.engine && (
        <div className="work-note" title={work.engine}>
          Evoroute가 응답하지 않아 맡긴 작업의 상태를 볼 수 없습니다. <button onClick={startEngine}>켜기</button>
        </div>
      )}
      {work.errors.map((error) => (
        <p key={error} className="work-note" role="alert">
          {error}
        </p>
      ))}
      <ul>
        {shown.map((item) => (
          <li key={item.key}>
            {item.key === renaming ? (
              <RenameField title={item.title} onDone={(name) => rename(item, name)} />
            ) : (
              <Row
                item={item}
                onOpen={() => onOpen(item.open.kind, item.open.params)}
                onMenu={(at) => setMenu({ item, at })}
              />
            )}
          </li>
        ))}
      </ul>
      {shown.length === 0 && (
        <p className="empty">{items.length > 0 ? "찾는 작업이 없습니다." : "아직 작업이 없습니다. +를 눌러 시작하세요."}</p>
      )}
      <button className="work-row work-past" onClick={() => onOpen("records")}>
        <HistoryIcon />
        <span className="work-title">지난 기록</span>
      </button>
      {menu && (
        <ItemMenu
          at={menu.at}
          onRename={() => {
            setMenu(undefined);
            setRenaming(menu.item.key);
          }}
          onRemove={() => {
            setMenu(undefined);
            setRemoving(menu.item);
          }}
          onClose={() => setMenu(undefined)}
        />
      )}
      {removing && (
        <RemoveDialog
          item={removing}
          onOpen={() => onOpen(removing.open.kind, removing.open.params)}
          onRemoved={() => onRemoved(removing)}
          onClose={() => setRemoving(undefined)}
        />
      )}
    </nav>
  );
}

interface RowProps {
  item: WorkItem;
  onOpen(): void;
  onMenu(at: { x: number; y: number }): void;
}

function Row({ item, onOpen, onMenu }: RowProps) {
  const Icon = ICONS[item.kind];
  const time = elapsed(item.at, Date.now());
  const onContextMenu = (event: MouseEvent) => {
    event.preventDefault();
    onMenu({ x: event.clientX, y: event.clientY });
  };
  return (
    <div className="work-item" onContextMenu={onContextMenu}>
      <button className="work-row" title={item.title} onClick={onOpen}>
        <Icon />
        <span className="work-title">
          {item.title}
          <small>{[item.detail, item.state && STATE_NAMES[item.state], time].filter(Boolean).join(" · ")}</small>
        </span>
        {item.state && <StateMark state={item.state} />}
      </button>
      <button
        className="work-more"
        aria-label={`${item.title} 메뉴`}
        title="이름 바꾸기, 삭제"
        onClick={({ currentTarget }) => {
          const { left, bottom } = currentTarget.getBoundingClientRect();
          onMenu({ x: left, y: bottom + 2 });
        }}
      >
        <MoreIcon />
      </button>
    </div>
  );
}

function describeSlack(slack: SlackState | null): string {
  if (!slack?.team) return "연결 안 됨";
  return slack.enabled ? `채널 ${slack.channels.length}개` : "꺼짐";
}
