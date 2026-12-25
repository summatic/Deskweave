import { invoke } from "@tauri-apps/api/core";
import { useCallback, useEffect, useState } from "react";
import { choiceName } from "../secretary/model.ts";
import { LEVEL_NAMES, type Level, type Proposal, proposalText } from "./model.ts";

interface ProposalsProps {
  /** The levels changed, because the user took a proposal. */
  onTaken(): Promise<void>;
}

/** What past work says for another model at a difficulty. Hidden when it says nothing. */
export function Proposals({ onTaken }: ProposalsProps) {
  const [proposals, setProposals] = useState<Proposal[]>([]);
  const [error, setError] = useState("");
  const [busy, setBusy] = useState(false);

  const load = useCallback(async () => {
    try {
      setProposals(await invoke<Proposal[]>("workflow_proposals"));
    } catch (cause) {
      setError(String(cause));
    }
  }, []);
  useEffect(() => void load(), [load]);

  const take = async (level: Level) => {
    setBusy(true);
    setError("");
    try {
      await invoke("workflow_take_proposal", { level });
      await onTaken();
    } catch (cause) {
      setError(String(cause));
    } finally {
      setBusy(false);
      await load();
    }
  };
  if (proposals.length === 0 && !error) return null;
  return (
    <section className="flow-proposals" aria-label="지난 결과로 본 제안">
      <h3>지난 결과로 본 제안</h3>
      {proposals.map((proposal) => (
        <div key={proposal.level} className="flow-row">
          <p>
            <strong>
              {LEVEL_NAMES[proposal.level]}: {choiceName(proposal.now.choice)} → {choiceName(proposal.other.choice)}
            </strong>
            <br />
            {proposalText(proposal)}
          </p>
          <button disabled={busy} onClick={() => take(proposal.level)}>
            {proposal.back ? "되돌리기" : "바꾸기"}
          </button>
        </div>
      ))}
      {error && <p className="error" role="alert">{error}</p>}
    </section>
  );
}
