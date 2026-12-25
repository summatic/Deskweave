import { invoke } from "@tauri-apps/api/core";
import { type FormEvent, useEffect, useState } from "react";
import type { SpaceInfo } from "../pane.ts";
import { AGENT_NAMES } from "../panes/agents-model.ts";
import { AssistantSettings } from "../secretary/AssistantSettings.tsx";
import { LEVELS_CHANGED } from "../work/listing.ts";
import { LevelsForm } from "../workflows/LevelsForm.tsx";
import type { Levels } from "../workflows/model.ts";
import "../workflows/workflows.css";
import { Problem } from "./fields.tsx";
import type { Preferences } from "./preferences.ts";

/** Everything here counts for one window. */
export function AgentSettings({ space }: { space: SpaceInfo }) {
  return (
    <>
      <AssistantSettings space={space.id} />
      <LevelSettings space={space} />
      <Instructions space={space} />
      <Runs />
    </>
  );
}

function LevelSettings({ space }: { space: SpaceInfo }) {
  const [levels, setLevels] = useState<Levels>();
  const [status, setStatus] = useState("");
  useEffect(() => {
    invoke<{ levels: Levels }>("workflow_library").then(
      ({ levels }) => setLevels(levels),
      (reason) => setStatus(String(reason)),
    );
  }, []);
  const save = async (levels: Levels) => {
    try {
      await invoke("workflow_levels", { levels });
      window.dispatchEvent(new Event(LEVELS_CHANGED));
      setStatus("저장했습니다.");
    } catch (reason) {
      setStatus(String(reason));
    }
  };
  return (
    <section>
      {levels && <LevelsForm space={space.id} levels={levels} onSave={save} />}
      {status && <p role="status">{status}</p>}
    </section>
  );
}

type Instructed = "claude" | "codex";

/** The file that agents started in the window's terminals read first. Evoroute starts Claude Code without it. */
function Instructions({ space }: { space: SpaceInfo }) {
  const [agent, setAgent] = useState<Instructed>("claude");
  const [saved, setSaved] = useState<string>();
  const [text, setText] = useState("");
  const [status, setStatus] = useState("");
  useEffect(() => {
    let left = false;
    invoke<string>("instructions", { agent }).then(
      (found) => {
        if (left) return;
        setSaved(found);
        setText(found);
        setStatus("");
      },
      (reason) => !left && setStatus(String(reason)),
    );
    return () => {
      left = true;
    };
  }, [agent]);
  const submit = async (event: FormEvent) => {
    event.preventDefault();
    try {
      await invoke("save_instructions", { agent, before: saved, text });
      setSaved(text);
      setStatus("저장했습니다. 새로 시작하는 에이전트부터 따릅니다.");
    } catch (reason) {
      setStatus(String(reason));
    }
  };
  const changed = saved !== undefined && text !== saved;
  return (
    <section>
      <h3>에이전트 지침</h3>
      <form className="settings-instructions" onSubmit={submit}>
        <p>
          터미널에서 켠 에이전트가 시작할 때 읽습니다. 말투나 작업 규칙을 적으세요. 비서와 맡긴 작업은 따르지 않을 수 있습니다. 맡긴
          작업에는 위의 ‘코드를 고치는 방식’이나 봇의 지시문을 쓰세요.
        </p>
        {space.id === "personal" && (
          <select
            aria-label="지침을 읽을 에이전트"
            value={agent}
            disabled={changed}
            title={changed ? "먼저 저장하거나 되돌려 주세요" : undefined}
            onChange={(event) => {
              setSaved(undefined);
              setAgent(event.target.value as Instructed);
            }}
          >
            {(["claude", "codex"] as const).map((agent) => (
              <option key={agent} value={agent}>
                {AGENT_NAMES[agent]}
              </option>
            ))}
          </select>
        )}
        <textarea
          aria-label="에이전트 지침"
          rows={8}
          spellCheck={false}
          value={text}
          disabled={saved === undefined}
          onChange={(event) => setText(event.target.value)}
        />
        <div className="account-buttons">
          <button type="button" disabled={!changed} onClick={() => setText(saved!)}>
            되돌리기
          </button>
          <button disabled={!changed}>저장</button>
        </div>
      </form>
      {status && <p role="status">{status}</p>}
    </section>
  );
}

function Runs() {
  const [runs, setRuns] = useState("");
  const [status, setStatus] = useState("");
  const [error, setError] = useState("");
  useEffect(() => {
    invoke<Preferences>("preferences").then(
      ({ runs_per_hour }) => setRuns(String(runs_per_hour)),
      (reason) => setError(String(reason)),
    );
  }, []);
  const save = async (event: FormEvent) => {
    event.preventDefault();
    setStatus("");
    setError("");
    try {
      await invoke("save_runs_per_hour", { runs: Number(runs) });
      setStatus("저장했습니다. Evoroute를 다시 시작한 뒤부터 적용됩니다. ‘관리’ 탭에서 끝내면 다음에 필요할 때 다시 시작합니다.");
    } catch (reason) {
      setError(String(reason));
    }
  };
  return (
    <section>
      <h3>맡기는 작업</h3>
      <form className="settings-line" onSubmit={save}>
        <span>
          한 시간에 시작할 수 있는 작업 수
          <small>하루에는 이 수의 10배까지 시도합니다. Evoroute 설정 파일에 적은 값이 있으면 그 값이 먼저입니다.</small>
        </span>
        <input
          aria-label="한 시간에 시작할 수 있는 작업 수"
          type="number"
          min={1}
          max={1000}
          required
          value={runs}
          onChange={(event) => setRuns(event.target.value)}
        />
        <button>저장</button>
      </form>
      {status && <p role="status">{status}</p>}
      <Problem>{error}</Problem>
    </section>
  );
}
