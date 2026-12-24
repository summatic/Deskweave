import { useContext, useState } from "react";
import { readiness } from "../accounts.ts";
import { AccountContext } from "../use-accounts.ts";
import type { AgentName } from "./model.ts";
import { useModels } from "./models-store.ts";

/** No model has this name. */
const TYPED = "*";

interface ModelSelectProps {
  label: string;
  agent: AgentName;
  /** Empty for the agent's own default. */
  model: string;
  onChange(model: string): void;
}

/** One of the agent's known models, its default, or a typed name, with what is left of its plan. Give it the agent as its key. */
export function ModelSelect({ label, agent, model, onChange }: ModelSelectProps) {
  const [typing, setTyping] = useState(false);
  const status = useContext(AccountContext);
  // Antigravity does not tell its account or usage.
  const ready = status && agent !== "agy" ? readiness(status, agent, model) : undefined;
  const models = useModels()[agent];
  const typed = typing || (model !== "" && !models.some(({ name }) => name === model));
  return (
    <>
      <select
        aria-label={label}
        value={typed ? TYPED : model}
        onChange={(event) => {
          const { value } = event.target;
          setTyping(value === TYPED);
          onChange(value === TYPED ? "" : value);
        }}
      >
        <option value="">기본 모델</option>
        {models.map(({ name, label }) => (
          <option key={name} value={name}>
            {label}
          </option>
        ))}
        <option value={TYPED}>직접 입력</option>
      </select>
      {typed && (
        <input
          aria-label={`${label} 이름`}
          placeholder="모델 이름 (비우면 기본 모델)"
          value={model}
          spellCheck={false}
          autoCapitalize="off"
          onChange={(event) => {
            setTyping(true);
            onChange(event.target.value);
          }}
        />
      )}
      {ready && (
        <small className="model-ready" data-warn={ready.warn}>
          {ready.text}
        </small>
      )}
    </>
  );
}
