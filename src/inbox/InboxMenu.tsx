import { InboxIcon } from "../icons.tsx";
import { Popover } from "../popover.tsx";
import { InboxList } from "./InboxList.tsx";
import { type Item, sectionsOf } from "./items.ts";
import { useInbox } from "./store.ts";

/** Stays in the header, so that what waits is in sight in every profile. */
export function InboxMenu({ onOpen }: { onOpen(item: Item): void }) {
  const { items, errors, seen } = useInbox();
  const count = (turn: Item["turn"]) =>
    sectionsOf(items, seen).find((section) => section.turn === turn)?.items.length ?? 0;
  const answers = count("answer");
  const done = count("done");
  const label = [
    "내 차례",
    answers > 0 && `답 필요 ${answers}`,
    done > 0 && `끝남 ${done}`,
    errors.length > 0 && "상태를 읽지 못함",
  ]
    .filter(Boolean)
    .join(" · ");
  return (
    <Popover
      title={label}
      label={
        <span className="inbox-label">
          <InboxIcon />
          내 차례
          {answers > 0 && <span className="inbox-count">{answers}</span>}
          {answers === 0 && (done > 0 || errors.length > 0) && <span className="inbox-dot" />}
        </span>
      }
    >
      {(close) => (
        <InboxList
          onOpen={(item) => {
            close();
            onOpen(item);
          }}
        />
      )}
    </Popover>
  );
}
