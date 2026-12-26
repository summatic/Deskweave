import { invoke } from "@tauri-apps/api/core";
import { type ComponentType, type MouseEvent, useState } from "react";
import { BotMenu } from "../bots/BotMenu.tsx";
import { AgentIcon, DocumentIcon, HistoryIcon, MoreIcon, PlusIcon, SearchIcon, SessionIcon, WorkflowIcon } from "../icons.tsx";
import { elapsed } from "../inbox/items.ts";
import { PaneMenu } from "../pane-menu.tsx";
import { below, type Point, Popover } from "../popover.tsx";
import type { Secretary } from "../secretary/model.ts";
import { StateMark } from "../state.tsx";
import { type State, STATE_NAMES, STATES } from "../states.ts";
import { Connections } from "./Connections.tsx";
import { ItemMenu, RemoveDialog, RenameField } from "./ItemDialogs.tsx";
import { filterWork, grouped, type WorkItem, type WorkKind } from "./items.ts";
import { renameWork } from "./listing.ts";
import type { Work } from "./use-work.ts";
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
  /** The keys of the items whose panes are in front. */
  current: ReadonlySet<string>;
  onOpen(kind: string, params?: object): void;
  /** Goes to the chat. */
  onSecretary(): void;
  onRemoved(item: WorkItem): void;
  notify(message: string): void;
}

/**
 * From what is used most to what is only set up now and then: the secretary, everything that is or was
 * worked on in this window, the bots, and what connects to the outside.
 */
export function WorkMenu({ secretary, work, items, current, onOpen, onSecretary, onRemoved, notify }: WorkMenuProps) {
  const [state, setState] = useState<State | "">("");
  const [search, setSearch] = useState("");
  const [searching, setSearching] = useState(false);
  const [menu, setMenu] = useState<{ item: WorkItem; at: Point }>();
  /** The key of the item whose name is being changed. */
  const [renaming, setRenaming] = useState("");
  const [removing, setRemoving] = useState<WorkItem>();
  const shown = filterWork(items, state, search);

  const toggleSearch = () => {
    // Nothing may stay out of the list because of words that cannot be seen.
    setSearch("");
    setState("");
    setSearching(!searching);
  };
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
      <button className="quiet row work-row work-secretary" onClick={onSecretary}>
        <AgentIcon />
        <strong className="work-title">비서</strong>
        <span className="work-meta">{secretary.ready ? (secretary.model ?? "준비됨") : "연결 안 됨"}</span>
      </button>

      <div className="work-head">
        <h2>작업</h2>
        <button className="quiet" aria-label="작업 찾기" title="이름과 상태로 찾기" aria-pressed={searching} onClick={toggleSearch}>
          <SearchIcon />
        </button>
        <Popover label={<PlusIcon />} title="새로 열기">
          {(close) => (
            <PaneMenu
              onOpen={(kind) => {
                close();
                onOpen(kind);
              }}
            />
          )}
        </Popover>
      </div>
      {searching && (
        <div className="work-filter">
          <input
            type="search"
            autoFocus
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
      )}
      {work.engine && (
        <div className="note work-note" title={work.engine}>
          Evoroute가 응답하지 않아 맡긴 작업의 상태를 볼 수 없습니다. <button onClick={startEngine}>켜기</button>
        </div>
      )}
      {work.errors.map((error) => (
        <p key={error} className="note work-note error" role="alert">
          {error}
        </p>
      ))}
      <div className="work-list">
        {grouped(shown).map(({ title, items }) => (
          <section key={title} aria-label={title}>
            <h3>{title}</h3>
            <ul>
              {items.map((item) => (
                <li key={item.key}>
                  {item.key === renaming ? (
                    <RenameField title={item.title} onDone={(name) => rename(item, name)} />
                  ) : (
                    <Row
                      item={item}
                      current={current.has(item.key)}
                      onOpen={() => onOpen(item.open.kind, item.open.params)}
                      onMenu={(at) => setMenu({ item, at })}
                    />
                  )}
                </li>
              ))}
            </ul>
          </section>
        ))}
        {shown.length === 0 && (
          <p className="empty">{items.length > 0 ? "찾는 작업이 없습니다." : "아직 작업이 없습니다. +를 눌러 시작하세요."}</p>
        )}
      </div>
      <button className="quiet row work-row work-past" onClick={() => onOpen("records")}>
        <HistoryIcon />
        <span className="work-title">지난 기록</span>
      </button>
      <div className="work-below">
        <BotMenu slack={work.slack} onOpen={onOpen} />
        <Connections slack={work.slack} machine={work.machine} onOpen={onOpen} />
      </div>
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
  current: boolean;
  onOpen(): void;
  onMenu(at: Point): void;
}

function Row({ item, current, onOpen, onMenu }: RowProps) {
  const Icon = ICONS[item.kind];
  const time = elapsed(item.at, Date.now());
  const onContextMenu = (event: MouseEvent) => {
    event.preventDefault();
    onMenu({ x: event.clientX, y: event.clientY });
  };
  return (
    <div className="work-item" onContextMenu={onContextMenu}>
      <button className="quiet row work-row" title={[item.title, item.state && STATE_NAMES[item.state]].filter(Boolean).join(" · ")} aria-current={current || undefined} onClick={onOpen}>
        <Icon />
        <span className="work-title">
          {item.title}
          <small>{[item.detail, time].filter(Boolean).join(" · ")}</small>
        </span>
        {item.state && <StateMark state={item.state} />}
      </button>
      <button
        className="quiet work-more"
        aria-label={`${item.title} 메뉴`}
        title="이름 바꾸기, 삭제"
        onClick={({ currentTarget }) => onMenu(below(currentTarget))}
      >
        <MoreIcon />
      </button>
    </div>
  );
}
