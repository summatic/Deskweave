import { invoke } from "@tauri-apps/api/core";
import { useEffect, useState } from "react";
import type { Attempt, AttemptDetail } from "../panes/agents-model.ts";
import { readTokens, type Tokens } from "./model.ts";

/** What an ended attempt used does not change, so it is asked once. */
const known = new Map<string, Tokens | null>();

/** The tokens of the ended attempts by their IDs. Null where the agent did not tell. */
export function useTokens(attempts: Pick<Attempt, "id" | "finished_at">[], visible: boolean): ReadonlyMap<string, Tokens | null> {
  const [, setCount] = useState(0);
  const missing = attempts.filter(({ id, finished_at }) => finished_at !== null && !known.has(id)).map(({ id }) => id);
  const key = missing.join(" ");
  useEffect(() => {
    if (!visible || key === "") return;
    let current = true;
    const ask = async (id: string) => {
      const { attempt } = await invoke<AttemptDetail>("evoroute_attempt", { id });
      known.set(id, readTokens(attempt.provider_usage));
    };
    // The panes show themselves when Evoroute does not answer. Tokens are only an addition.
    void Promise.allSettled(key.split(" ").map(ask)).then(() => current && setCount((count) => count + 1));
    return () => {
      current = false;
    };
  }, [key, visible]);
  return known;
}
