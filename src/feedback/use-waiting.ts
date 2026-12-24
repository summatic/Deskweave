import { questionsOf } from "../inbox/items.ts";
import { useInbox } from "../inbox/store.ts";
import { tasksToReview } from "../secretary/model.ts";
import { useChat } from "../secretary/store.ts";
import { sendsToReview } from "../slack/model.ts";

/** Everything that stands still until the user decides, for the feedback tab and for all places that count it. */
export function useWaiting() {
  const questions = questionsOf(useInbox().items);
  const chat = useChat();
  const tasks = tasksToReview(chat.tasks);
  const sends = sendsToReview(chat.sends);
  return { questions, tasks, sends, count: questions.length + tasks.length + sends.length };
}
