import { type State, STATE_NAMES } from "./states.ts";
import "./state.css";

/** Each state has its own shape too, so that it does not depend on the colour alone. */
export function StateMark({ state }: { state: State }) {
  return <span className="state-mark" data-state={state} role="img" aria-label={STATE_NAMES[state]} />;
}

export function StateName({ state }: { state: State }) {
  return (
    <span className="state" data-state={state}>
      {STATE_NAMES[state]}
    </span>
  );
}
