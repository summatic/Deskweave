import { useEffect } from "react";
import { definePane, type PaneProps } from "../pane.ts";
import { type ResultParams, ResultView } from "../results/ResultView.tsx";
import { useChat } from "../secretary/store.ts";

type Params = ResultParams & { task: string };

/** One result of a lead with all its versions. */
function TaskResultPane({ params, setParams, setTitle, open, notify }: PaneProps<Params>) {
  const { task, version, base } = params;
  const title = useChat().tasks.find(({ id }) => id === task)?.title;
  useEffect(() => setTitle(title ? `결과: ${title}` : "결과"), [title, setTitle]);
  if (!task) return null;
  return <ResultView task={task} version={version} base={base} onChange={setParams} onOpen={open} notify={notify} />;
}

export default definePane<Params>({ title: "결과", key: "task", listed: false, component: TaskResultPane });
