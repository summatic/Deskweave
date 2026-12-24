import { type ReactNode, useState } from "react";
import { FeedbackList } from "../feedback/FeedbackPanel.tsx";
import { ChevronIcon, CloseIcon, DocumentIcon } from "../icons.tsx";
import { elapsed, type Item } from "../inbox/items.ts";
import type { Side, SideSection } from "../layout.ts";
import { Resizer } from "../resizer.tsx";
import type { Task } from "../secretary/model.ts";
import type { Send } from "../slack/model.ts";
import { artifactRows, brainRows, type DocumentFile, type DocumentRow, findRows } from "./documents.ts";
import "./side.css";

/** How many documents a section shows. The rest is a click or a search away. */
const SHOWN = 8;
const FOUND = 50;

interface SidePanelProps {
  side: Side;
  /** Agents that asked something. */
  questions: Item[];
  tasks: Task[];
  /** Those of `tasks` that wait for the user's decision. */
  reviews: Task[];
  /** Messages to agents outside that wait for it too. */
  sends: Send[];
  artifacts: DocumentFile[];
  brain: DocumentFile[];
  onChange(change: Partial<Side>): void;
  onOpen(kind: string, params?: object): void;
}

/** What waits for the user, what agents made and what the user wrote down, in one place. */
export function SidePanel({ side, questions, tasks, reviews, sends, artifacts, brain, onChange, onOpen }: SidePanelProps) {
  const [search, setSearch] = useState("");
  const searching = search.trim() !== "";
  const sectionProps = (id: SideSection) => ({
    // Search finds documents, so these come into view and the rest makes room.
    folded: searching ? id === "feedback" : side.folded.includes(id),
    onFold: (folded: boolean) =>
      onChange({ folded: folded ? [...side.folded, id] : side.folded.filter((other) => other !== id) }),
  });
  const documents = (kind: string, rows: DocumentRow[], empty: string) => {
    const found = findRows(rows, search);
    const most = searching ? FOUND : SHOWN;
    return (
      <>
        {found.length === 0 && <p className="empty">{rows.length > 0 ? "찾는 문서가 없습니다." : empty}</p>}
        <ul>
          {found.slice(0, most).map((row) => (
            <li key={row.path}>
              <Row row={row} onOpen={() => (row.task ? onOpen("task-result", { task: row.task }) : onOpen(kind, { path: row.path }))} />
            </li>
          ))}
        </ul>
        <button className="side-more" onClick={() => onOpen(kind)}>
          전체 열기
        </button>
      </>
    );
  };

  return (
    <aside className="side" aria-label="모아보기" style={{ width: side.size }}>
      <Resizer edge="left" label="모아보기 너비" size={side.size} onResize={(size) => onChange({ size })} />
      <header>
        <input
          type="search"
          aria-label="문서 찾기"
          placeholder="문서 찾기"
          value={search}
          onChange={(event) => setSearch(event.target.value)}
        />
        <button aria-label="모아보기 닫기" title="모아보기 닫기" onClick={() => onChange({ open: false })}>
          <CloseIcon />
        </button>
      </header>
      <div className="side-sections">
        <Section title="피드백 대기" count={questions.length + reviews.length + sends.length} urgent {...sectionProps("feedback")}>
          <FeedbackList questions={questions} tasks={reviews} sends={sends} onOpen={onOpen} />
        </Section>
        <Section title="Artifacts" {...sectionProps("artifacts")}>
          {documents("artifacts", artifactRows(tasks, artifacts), "에이전트가 만든 문서가 여기에 나타납니다.")}
        </Section>
        <Section title="Second brain" {...sectionProps("brain")}>
          {documents("brain", brainRows(brain), "second-brain 폴더에 넣은 Markdown 문서가 여기에 나타납니다.")}
        </Section>
      </div>
    </aside>
  );
}

interface SectionProps {
  title: string;
  count?: number;
  /** Whether the count is of things that stand still until the user acts. */
  urgent?: boolean;
  folded: boolean;
  onFold(folded: boolean): void;
  children: ReactNode;
}

function Section({ title, count = 0, urgent, folded, onFold, children }: SectionProps) {
  return (
    <section aria-label={title}>
      <h2>
        <button aria-expanded={!folded} onClick={() => onFold(!folded)}>
          <ChevronIcon />
          {title}
          {urgent && count > 0 && <span className="count">{count}</span>}
        </button>
      </h2>
      {!folded && children}
    </section>
  );
}

function Row({ row, onOpen }: { row: DocumentRow; onOpen(): void }) {
  return (
    <button className="work-row" title={row.path} onClick={onOpen}>
      <DocumentIcon />
      <span className="work-title">
        {row.title}
        <small>{[row.detail, elapsed(row.at, Date.now())].filter(Boolean).join(" · ")}</small>
      </span>
    </button>
  );
}
