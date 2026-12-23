import { invoke } from "@tauri-apps/api/core";
import { useEffect, useState } from "react";
import { QuestionForm } from "../../workflows/QuestionForm.tsx";
import type { Question } from "../../workflows/model.ts";
import type { Item } from "../items.ts";
import "../../workflows/workflows.css";

/** Answers the question of a run without leaving the list. */
export default function WorkflowAnswer({ item }: { item: Item }) {
  const [question, setQuestion] = useState<Question | null>(null);
  const [status, setStatus] = useState("");

  useEffect(() => {
    invoke<{ interactions: Question[] }>("workflow_questions")
      .then(({ interactions }) => {
        const own = interactions.find(({ id }) => item.id === `run:${id}`);
        setQuestion(own ?? null);
        setStatus(own ? "" : "이미 답한 질문입니다.");
      })
      .catch((cause) => setStatus(String(cause)));
  }, [item.id]);

  if (status || !question) return <p className="inbox-error">{status || item.detail}</p>;
  return <QuestionForm question={question} onAnswered={() => setStatus("답을 보냈습니다.")} />;
}
