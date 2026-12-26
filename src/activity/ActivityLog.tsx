import { duration } from "../panes/agents-model.ts";
import { StateMark } from "../state.tsx";
import { type Call, countCalls, readLog } from "./model.ts";
import "./activity.css";

interface ActivityLogProps {
  log: string;
  /** Whether the agent has ended, so that nothing in it still runs. */
  ended: boolean;
}

/** What an agent said and which tools it used, in order. */
export function ActivityLog({ log, ended }: ActivityLogProps) {
  const all = readLog(log, ended);
  if (all.length === 0) return null;
  return (
    <details className="fold activity" open={!ended}>
      <summary>
        진행 기록 <small>{countCalls(all)}</small>
      </summary>
      <ol>
        {all.map((one, index) => (
          <li key={one.kind === "call" ? one.id : index}>
            {one.kind === "call" ? <CallView call={one} /> : one.kind === "said" ? <p>{one.text}</p> : <pre className="code">{one.text}</pre>}
          </li>
        ))}
      </ol>
    </details>
  );
}

function CallView({ call: { name, target, state, input, output, started, finished } }: { call: Call }) {
  return (
    <details className="fold call">
      <summary title={target}>
        <StateMark state={state} />
        <span>{name}</span>
        <code>{target}</code>
        {started !== null && finished !== null && <small>{duration(started, finished, finished)}</small>}
      </summary>
      {input && <pre className="code">{input}</pre>}
      {output && (
        <>
          <span className="muted">결과</span>
          <pre className="code">{output}</pre>
        </>
      )}
      {!output && state === "running" && <p className="muted">아직 결과가 없습니다.</p>}
    </details>
  );
}
