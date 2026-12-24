import { FeedbackList } from "../feedback/FeedbackPanel.tsx";
import { useWaiting } from "../feedback/use-waiting.ts";
import { definePane, type PaneProps } from "../pane.ts";

function FeedbackPane({ open }: PaneProps) {
  const { questions, tasks, sends } = useWaiting();
  return <FeedbackList questions={questions} tasks={tasks} sends={sends} onOpen={open} />;
}

export default definePane({ title: "피드백", component: FeedbackPane });
