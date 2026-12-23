/** The one set of states for nodes, runs, terminals and everything in the work list. */
export type State = "waiting" | "running" | "feedback" | "done" | "failed";

export const STATE_NAMES: Record<State, string> = {
  waiting: "대기",
  running: "실행",
  feedback: "피드백 대기",
  done: "완료",
  failed: "실패",
};

export const STATES = Object.keys(STATE_NAMES) as State[];
