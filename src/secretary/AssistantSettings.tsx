import { invoke } from "@tauri-apps/api/core";
import { type FormEvent, useEffect, useState } from "react";
import { AGENT_NAMES } from "../panes/agents-model.ts";
import { type AgentName, type Choice, EFFORTS } from "../workflows/model.ts";
import { ModelSelect } from "../workflows/ModelSelect.tsx";
import type { Assistants } from "./model.ts";
import { useChat } from "./store.ts";

const ROLES = [
  ["secretary", "비서"],
  ["lead", "리드"],
] as const;
/** The only agents that can be kept from changing files while they talk and plan. */
const AGENTS: AgentName[] = ["claude", "codex"];
const LINES = [5, 10, 15, 20, 30, 40, 50];

/** Who answers in the chat, who plans the work it hands on, and whether another agent may stand in. */
export function AssistantSettings({ space }: { space: string }) {
  const { connected } = useChat();
  const [assistants, setAssistants] = useState<Assistants>();
  const [status, setStatus] = useState("");

  useEffect(() => {
    if (connected) invoke<Assistants>("chat_assistants").then(setAssistants, (error) => setStatus(String(error)));
  }, [connected]);

  const change = (part: Partial<Assistants>) => {
    setStatus("");
    setAssistants({ ...assistants!, ...part });
  };
  const save = async (event: FormEvent) => {
    event.preventDefault();
    try {
      await invoke("chat_save_assistants", { assistants });
      setStatus("저장했습니다.");
    } catch (error) {
      setStatus(String(error));
    }
  };
  if (!connected) return null;
  const personal = space === "personal";
  return (
    <section>
      <h3>비서와 리드</h3>
      {assistants && (
        <form className="assistants" onSubmit={save}>
          {ROLES.map(([role, name]) => {
            const choice = assistants[role];
            const set = (part: Partial<Choice>) => change({ [role]: { ...choice, ...part } });
            const agents = AGENTS.filter((agent) => personal || agent === "claude" || agent === choice.agent);
            return (
              <div key={role}>
                <strong>{name}</strong>
                <select
                  aria-label={`${name} 에이전트`}
                  value={choice.agent}
                  onChange={(event) => set({ agent: event.target.value as AgentName, model: "", effort: "" })}
                >
                  {agents.map((agent) => (
                    <option key={agent} value={agent}>
                      {AGENT_NAMES[agent]}
                    </option>
                  ))}
                </select>
                <ModelSelect
                  key={choice.agent}
                  label={`${name} 모델`}
                  agent={choice.agent}
                  model={choice.model}
                  onChange={(model) => set({ model })}
                />
                <select aria-label={`${name} 강도`} value={choice.effort} onChange={(event) => set({ effort: event.target.value })}>
                  <option value="">기본 강도</option>
                  {EFFORTS[choice.agent].map((effort) => (
                    <option key={effort}>{effort}</option>
                  ))}
                </select>
              </div>
            );
          })}
          {personal ? (
            <label className="assistants-balance">
              <input
                type="checkbox"
                checked={assistants.balance}
                onChange={(event) => change({ balance: event.target.checked })}
              />
              <span>
                남은 사용량이{" "}
                <select
                  aria-label="이어받는 기준"
                  value={assistants.line}
                  disabled={!assistants.balance}
                  onChange={(event) => change({ line: Number(event.target.value) })}
                >
                  {LINES.map((line) => (
                    <option key={line} value={line}>
                      {line}%
                    </option>
                  ))}
                </select>{" "}
                아래로 떨어지면 다른 에이전트가 이어받기
                <small>Claude Code와 Codex가 모두 연결돼 있어야 합니다. 끄면 다 쓴 뒤 초기화될 때까지 기다립니다.</small>
              </span>
            </label>
          ) : (
            <p>이 창에서는 Claude Code만 맡습니다. 사용량을 다 쓰면 초기화될 때까지 기다렸다가 이어서 합니다.</p>
          )}
          <button>저장</button>
        </form>
      )}
      {status && <p role="status">{status}</p>}
    </section>
  );
}
