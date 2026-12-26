import type { CSSProperties } from "react";
import { type Attempt, duration } from "../panes/agents-model.ts";
import { STATE_NAMES } from "../states.ts";
import { addTokens, timeline, tokensDetail, tokensText } from "./model.ts";
import { useTokens } from "./use-tokens.ts";
import "./activity.css";

interface RunTimesProps {
  /** In the order they are shown in. */
  nodes: { id: string; name: string; attempts: Attempt[] }[];
  selected?: string;
  visible: boolean;
  onSelect(node: string): void;
}

/** How long each node of a run took, when, and what it used. */
export function RunTimes({ nodes, selected, visible, onSelect }: RunTimesProps) {
  const attempts = nodes.flatMap((node) => node.attempts);
  const known = useTokens(attempts, visible);
  const tokensOf = (some: Attempt[]) => addTokens(some.map(({ id }) => known.get(id)));
  const { rows, busy, idle } = timeline(nodes, Date.now());
  const total = tokensOf(attempts);
  if (busy === 0) return null;
  return (
    <details className="fold times">
      <summary>
        시간과 토큰 <small title={total ? tokensDetail(total) : undefined}>{[duration(0, busy, busy), total && tokensText(total)].filter(Boolean).join(" · ")}</small>
      </summary>
      <div className="times-rows">
        {rows.map(({ id, bars, busy }, index) => {
          const { name, attempts } = nodes[index];
          const tokens = tokensOf(attempts);
          return (
            <button key={id} type="button" className="quiet row times-row" aria-pressed={id === selected} onClick={() => onSelect(id)}>
              <span className="times-name">{name}</span>
              <span className="times-track">
                {bars.map(({ attempt, state, start, width }) => (
                  <span
                    key={attempt}
                    data-state={state}
                    title={STATE_NAMES[state]}
                    style={{ "--start": start, "--width": width } as CSSProperties}
                  />
                ))}
              </span>
              <span className="times-value">{bars.length > 0 && duration(0, busy, busy)}</span>
              <span className="times-value" title={tokens ? tokensDetail(tokens) : undefined}>
                {tokens && tokensText(tokens)}
              </span>
            </button>
          );
        })}
      </div>
      {idle >= 60_000 && <p className="muted">아무 노드도 일하지 않은 시간({duration(0, idle, idle)})은 그래프에서 뺐습니다.</p>}
    </details>
  );
}
