import { AGENT_NAMES, type Mode } from "../panes/agents-model.ts";
import { ModelSelect } from "./ModelSelect.tsx";
import { type AgentName, agentsFor, type Choice, EFFORTS } from "./model.ts";

interface ChoicePickerProps {
  label: string;
  space: string;
  /** Null where the choice is for nodes of both kinds. */
  mode: Mode | null;
  choice: Choice | null;
  /** The only agents to choose from. All that the window has without it. */
  only?: AgentName[];
  onChange(choice: Choice): void;
}

/** An agent, one of its models and an effort. */
export function ChoicePicker({ label, space, mode, choice, only, onChange }: ChoicePickerProps) {
  const agent = choice?.agent;
  const usable = agentsFor(space, mode);
  const offered = only ?? agentsFor(space, null);
  // Antigravity's model names already hold the effort.
  const effortApplies = choice !== null && (choice.agent !== "agy" || choice.model === "" || choice.effort !== "");
  return (
    <div className="flow-choice">
      <select
        aria-label={`${label} 에이전트`}
        value={agent ?? ""}
        onChange={(event) => onChange({ agent: event.target.value as AgentName, model: "", effort: "" })}
      >
        {!agent && <option value="">정하지 않음</option>}
        {/* A choice that no longer fits stays visible, so that the user can see what to change. */}
        {agent && !offered.includes(agent) && <option value={agent}>{AGENT_NAMES[agent]} (쓸 수 없음)</option>}
        {offered.map((name) => (
          <option key={name} value={name} disabled={!usable.includes(name)}>
            {AGENT_NAMES[name]}
            {name === "codex" && mode !== "change" && " (수정 노드만)"}
          </option>
        ))}
      </select>
      {choice && (
        <ModelSelect
          key={choice.agent}
          label={`${label} 모델`}
          agent={choice.agent}
          model={choice.model}
          onChange={(model) => onChange({ ...choice, model, effort: choice.agent === "agy" && model ? "" : choice.effort })}
        />
      )}
      {choice && effortApplies && (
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
      )}
    </div>
  );
}
