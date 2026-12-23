import { invoke } from "@tauri-apps/api/core";
import { type FormEvent, useEffect, useState } from "react";
import { type Choice, EFFORTS } from "../workflows/model.ts";
import { ModelSelect } from "../workflows/ModelSelect.tsx";
import type { Assistants } from "./model.ts";
import { useChat } from "./store.ts";

const ROLES = [
  ["secretary", "비서"],
  ["lead", "리드"],
] as const;

/** Which model answers in the chat, and which one plans the work it hands on. */
export function AssistantSettings() {
  const { connected } = useChat();
  const [assistants, setAssistants] = useState<Assistants>();
  const [status, setStatus] = useState("");

  useEffect(() => {
    if (connected) invoke<Assistants>("chat_assistants").then(setAssistants, (error) => setStatus(String(error)));
  }, [connected]);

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
  return (
    <section>
      <h3>비서와 리드 · 지금은 Claude Code만 맡을 수 있습니다</h3>
      {assistants && (
        <form className="assistants" onSubmit={save}>
          {ROLES.map(([role, name]) => {
            const choice = assistants[role];
            const change = (part: Partial<Choice>) => {
              setStatus("");
              setAssistants({ ...assistants, [role]: { ...choice, ...part } });
            };
            return (
              <div key={role}>
                <strong>{name}</strong>
                <ModelSelect label={`${name} 모델`} agent={choice.agent} model={choice.model} onChange={(model) => change({ model })} />
                <select aria-label={`${name} 강도`} value={choice.effort} onChange={(event) => change({ effort: event.target.value })}>
                  <option value="">기본 강도</option>
                  {EFFORTS[choice.agent].map((effort) => (
                    <option key={effort}>{effort}</option>
                  ))}
                </select>
              </div>
            );
          })}
          <button>저장</button>
        </form>
      )}
      {status && <p role="status">{status}</p>}
    </section>
  );
}
