import { useId } from "react";
import { AGENT_NAMES } from "../panes/agents-model.ts";
import { type AgentName, type Choice, EFFORTS, MODELS } from "./model.ts";

interface ChoicePickerProps {
  label: string;
  agents: AgentName[];
  choice: Choice | null;
  onChange(choice: Choice): void;
}

/** An agent, one of its models and an effort. */
export function ChoicePicker({ label, agents, choice, onChange }: ChoicePickerProps) {
  const models = useId();
  const agent = choice?.agent;
  return (
    <div className="flow-choice">
      <select
        aria-label={`${label} 에이전트`}
        value={agent ?? ""}
        onChange={(event) => onChange({ agent: event.target.value as AgentName, model: "", effort: "" })}
      >
        {!agent && <option value="">정하지 않음</option>}
        {/* A choice that no longer fits stays visible, so that the user can see what to change. */}
        {agent && !agents.includes(agent) && <option value={agent}>{AGENT_NAMES[agent]} (쓸 수 없음)</option>}
        {agents.map((name) => (
          <option key={name} value={name}>
            {AGENT_NAMES[name]}
          </option>
        ))}
      </select>
      {choice && (
        <>
          <input
            aria-label={`${label} 모델`}
            placeholder="기본 모델"
            list={models}
            value={choice.model}
            spellCheck={false}
            autoCapitalize="off"
            onChange={(event) => onChange({ ...choice, model: event.target.value })}
          />
          <datalist id={models}>
            {MODELS[choice.agent].map((name) => (
              <option key={name} value={name} />
            ))}
          </datalist>
          <select
            aria-label={`${label} 강도`}
            value={choice.effort}
            onChange={(event) => onChange({ ...choice, effort: event.target.value })}
          >
            <option value="">기본 강도</option>
            {EFFORTS[choice.agent].map((name) => (
              <option key={name}>{name}</option>
            ))}
          </select>
        </>
      )}
    </div>
  );
}
