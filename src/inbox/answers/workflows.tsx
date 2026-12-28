import { invoke } from "@tauri-apps/api/core";
import { useEffect, useState } from "react";
import type { AttemptDetail } from "../../panes/agents-model.ts";
import { Prose } from "../../prose.tsx";
import type { Question, RunDetail } from "../../workflows/model.ts";
import { QuestionForm } from "../../workflows/QuestionForm.tsx";
import { ReviewForm } from "../../workflows/ReviewForm.tsx";
import type { Item } from "../items.ts";
import "../../workflows/workflows.css";

type Asked =
  | { kind: "question"; question: Question }
  | { kind: "review"; attempt: string; name: string; result: string };

/** What a run waits for: an answer to its agent, or the approval of a result. */
async function read(item: Item): Promise<Asked | null> {
  const { interactions } = await invoke<{ interactions: Question[] }>("workflow_questions");
  const question = interactions.find(({ id }) => item.id === `run:${id}`);
  if (question) return { kind: "question", question };
  const { steps, graph } = await invoke<RunDetail>("workflow_run_detail", { id: item.open.params.run });
  const step = steps.find(({ status, attempts }) => status === "waiting_review" && item.id === `run:${attempts.at(-1)?.id}`);
  if (!step) return null;
  const attempt = step.attempts.at(-1)!.id;
  const { final_output } = await invoke<AttemptDetail>("evoroute_attempt", { id: attempt });
  const name = graph.nodes.find(({ id }) => id === step.step_id)?.name ?? "";
  return { kind: "review", attempt, name, result: final_output?.text ?? "" };
}

/** Lets the user answer without leaving the list. */
export default function WorkflowAnswer({ item }: { item: Item }) {
  const [asked, setAsked] = useState<Asked | null>(null);
  const [status, setStatus] = useState("");

  useEffect(() => {
    read(item)
      .then((asked) => {
        setAsked(asked);
        setStatus(asked ? "" : "이미 답한 질문입니다.");
      })
      .catch((cause) => setStatus(String(cause)));
  }, [item.id]);

  if (status || !asked) return <p className="error">{status || item.detail}</p>;
  if (asked.kind === "question") {
    return <QuestionForm question={asked.question} onAnswered={() => setStatus("답을 보냈습니다.")} />;
  }
  return (
    <>
      <div className="flow-evidence">
        <Prose text={asked.result} />
      </div>
      <ReviewForm
        run={String(item.open.params.run)}
        attempt={asked.attempt}
        name={asked.name}
        rejected={false}
        blocked=""
        onDecided={() => setStatus("결정을 전달했습니다.")}
      />
    </>
  );
}
