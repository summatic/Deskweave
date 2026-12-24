import { questionsOf } from "../inbox/items.ts";
import { useInbox } from "../inbox/store.ts";
import { tasksToReview } from "../secretary/model.ts";
import { useChat } from "../secretary/store.ts";

/** Everything that stands still until the user decides, for the feedback tab and for all places that count it. */
export function useWaiting() {
  const questions = questionsOf(useInbox().items);
  const tasks = tasksToReview(useChat().tasks);
  return { questions, tasks, count: questions.length + tasks.length };
}
