import { useState } from "react";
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

/** One of the agent's known models, its default, or a typed name. Give it the agent as its key. */
export function ModelSelect({ label, agent, model, onChange }: ModelSelectProps) {
  const [typing, setTyping] = useState(false);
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
    </>
  );
}
