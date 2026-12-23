import { type ComponentType, useEffect, useState } from "react";
import { elapsed, type Item, sectionsOf } from "./items.ts";
import { markSeen, useInbox } from "./store.ts";
import "./inbox.css";

const CLOCK_MS = 30_000;

/**
 * To let the user answer without leaving the list, add src/inbox/answers/<kind>.tsx, named after the
 * pane that the item opens. Its default export is a component that gets the item.
 */
const files = import.meta.glob<ComponentType<{ item: Item }>>("./answers/*.tsx", {
  eager: true,
  import: "default",
});

export function InboxList({ onOpen }: { onOpen(item: Item): void }) {
  const { items, errors, seen } = useInbox();
  const [now, setNow] = useState(Date.now);
  useEffect(() => {
    setNow(Date.now());
    const timer = setInterval(() => setNow(Date.now()), CLOCK_MS);
    return () => clearInterval(timer);
  }, [items]);

  const sections = sectionsOf(items, seen);
  return (
    <div className="inbox">
      {errors.map((error) => (
        <p key={error} className="inbox-error">
          상태를 읽지 못했습니다. {error}
        </p>
      ))}
      {sections.length === 0 && errors.length === 0 && (
        <p className="empty">
          지금은 기다리는 일이 없습니다. 터미널에서 켠 에이전트도 답이 필요하면 여기에 나타납니다.
        </p>
      )}
      {sections.map(({ turn, title, items }) => (
        <section key={turn} className={`inbox-${turn}`}>
          <h2>
            {title} <span>{items.length}</span>
          </h2>
          {items.map((item) => (
            <Row key={item.id} item={item} now={now} onOpen={onOpen} />
          ))}
        </section>
      ))}
    </div>
  );
}

function Row({ item, now, onOpen }: { item: Item; now: number; onOpen(item: Item): void }) {
  const Answer = item.turn === "answer" ? files[`./answers/${item.open.kind}.tsx`] : undefined;
  return (
    <article>
      <button
        onClick={() => {
          if (item.turn === "done") markSeen(item);
          onOpen(item);
        }}
      >
        <span className="inbox-head">
          <strong>{item.title || item.agent}</strong>
          <time>{elapsed(item.since, now)}</time>
        </span>
        {item.title && <span className="inbox-agent">{item.agent}</span>}
        {item.detail && !Answer && (
          <span className={item.turn === "answer" ? "inbox-question" : "inbox-agent"}>{item.detail}</span>
        )}
      </button>
      {Answer && <Answer item={item} />}
    </article>
  );
}
