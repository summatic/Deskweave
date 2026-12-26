import { invoke } from "@tauri-apps/api/core";
import { type ReactNode, useState } from "react";
import { AGENT_NAMES, type AttemptDetail, duration, failureName } from "../panes/agents-model.ts";
import { ActivityLog } from "../activity/ActivityLog.tsx";
import { TokensUsed } from "../activity/TokensUsed.tsx";
import { useTokens } from "../activity/use-tokens.ts";
import { usePolling } from "../polling.ts";
import { StateName } from "../state.tsx";
import { type FlowNode, phaseOf, type RunDetail, waitReason } from "./model.ts";

interface NodeResultProps {
  node: FlowNode;
  detail: RunDetail;
  names: Map<string, string>;
  visible: boolean;
  /** Shown under the result. */
  review?: ReactNode;
  onCopied(): void;
  /** `node` is missing while it works, because its changes are not kept apart yet. */
  onShowChanges?(folder: string, node?: FlowNode): void;
}

/** What one node of a run did: its answer, its tries and its log. */
export function NodeResult({ node, detail, names, visible, review, onCopied, onShowChanges }: NodeResultProps) {
  const [answer, setAnswer] = useState<AttemptDetail["final_output"]>(null);
  const [log, setLog] = useState("");
  const [error, setError] = useState("");
  const [loaded, setLoaded] = useState("");
  const step = detail.steps.find((other) => other.step_id === node.id);
  const last = step?.attempts.at(-1);
  // A finished try does not change, so it is read once.
  const state = `${last?.id} ${last?.status} ${step?.status}`;

  usePolling(visible && last !== undefined && loaded !== state, state, async (isCurrent) => {
    try {
      const id = last!.id;
      const [tail, attempt] = await Promise.all([
        invoke<{ text: string | null }>("evoroute_log", { id }),
        last!.finished_at === null ? null : invoke<AttemptDetail>("evoroute_attempt", { id }),
      ]);
      if (!isCurrent()) return;
      setLog(tail.text ?? "");
      setAnswer(attempt?.final_output ?? null);
      setError("");
      if (step!.finished_at !== null) setLoaded(state);
    } catch (cause) {
      if (isCurrent()) setError(String(cause));
    }
  });

  const tokens = useTokens(step?.attempts ?? [], visible);

  if (!step) return null;
  const phase = phaseOf(step, detail.mission);
  const reason = waitReason(step, detail, node, names);
  const failedCheck = last?.verifications.find((check) => check.type === "command" && check.verdict === "fail");

  return (
    <div className="flow-form">
      <h3>{node.name}</h3>
      <p>
        <StateName state={phase} />{" "}
        {duration(step.started_at, step.finished_at, Date.now())}
      </p>
      {reason && <p className="muted">{reason}</p>}
      {phase === "failed" && step.attempts.length === 0 && !reason && step.output_summary && <p className="error">{step.output_summary}</p>}
      <ol className="flow-attempts">
        {step.attempts.map((attempt) => (
          <li key={attempt.id}>
            {[AGENT_NAMES[attempt.agent] ?? attempt.agent, attempt.model_resolved ?? attempt.model, attempt.effort].filter(Boolean).join(" · ")}{" "}
            {duration(attempt.started_at, attempt.finished_at, Date.now())}
            <TokensUsed tokens={tokens.get(attempt.id)} />
            {attempt.fail_class && <span className="error"> {failureName(attempt.fail_class)}</span>}
          </li>
        ))}
      </ol>
      {error && <p className="error" role="alert">{error}</p>}
      {failedCheck && (
        <>
          <h4>확인 명령 실패</h4>
          <pre className="code">{failedCheck.evidence}</pre>
        </>
      )}
      {node.mode === "change" && step.workspace && onShowChanges && (
        <button type="button" onClick={() => onShowChanges(step.workspace!, phase === "running" ? undefined : node)}>
          바뀐 코드 보기
        </button>
      )}
      {answer?.text && step.status !== "waiting_input" && (
        <>
          <h4>
            결과{" "}
            <button
              type="button"
              onClick={async () => {
                await navigator.clipboard.writeText(answer.text ?? "");
                onCopied();
              }}
            >
              복사
            </button>
          </h4>
          <pre className="code">{answer.text}</pre>
          {answer.truncated && <p className="muted">길어서 앞부분만 보입니다.</p>}
        </>
      )}
      {review}
      <ActivityLog log={log} ended={last !== undefined && last.finished_at !== null} />
      <details>
        <summary>맡긴 일</summary>
        <pre className="code">{node.prompt}</pre>
      </details>
    </div>
  );
}
