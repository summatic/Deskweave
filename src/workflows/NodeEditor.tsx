import type { Bot } from "../bots/model.ts";
import type { Mode } from "../panes/agents-model.ts";
import { AGENT_NAMES } from "../panes/agents-model.ts";
import { ChoicePicker } from "./ChoicePicker.tsx";
import {
  agentsFor,
  canConnect,
  describeChoice,
  type FlowNode,
  type Level,
  LEVEL_NAMES,
  type Levels,
  LEVELS,
  SUGGESTED_LEVELS,
} from "./model.ts";

/** In front of a bot's ID in the list of who can do the work. */
const BOT = "bot:";

interface NodeEditorProps {
  space: string;
  node: FlowNode;
  nodes: FlowNode[];
  levels: Levels;
  bots: Bot[];
  onChange(change: Partial<FlowNode>): void;
  onOpenLevels(): void;
  onFillLevels(): void;
  onRemove(): void;
}

export function NodeEditor({ space, node, nodes, levels, bots, onChange, onOpenLevels, onFillLevels, onRemove }: NodeEditorProps) {
  const agents = agentsFor(space, node.mode);
  const { worker } = node;
  const bot = worker.by === "bot" ? bots.find(({ id }) => id === worker.bot) : undefined;
  const chosen = worker.by === "choice" ? worker : (bot?.choice ?? levels[worker.level]);
  const others = nodes.filter((other) => other.id !== node.id);

  return (
    <div className="flow-form">
      <label>
        이름
        <input value={node.name} maxLength={40} onChange={(event) => onChange({ name: event.target.value })} />
      </label>
      <label>
        할 일
        <textarea
          rows={7}
          value={node.prompt}
          placeholder="이 노드의 에이전트가 할 일을 적어 주세요"
          onChange={(event) => onChange({ prompt: event.target.value })}
        />
      </label>
      <p className="flow-hint">실행할 때 적는 전체 요청과 앞 노드의 결과는 자동으로 함께 전달됩니다.</p>
      <label>
        작업 방식
        <select value={node.mode} onChange={(event) => onChange({ mode: event.target.value as Mode })}>
          <option value="ask">읽고 답하기</option>
          <option value="change">복제본에서 수정</option>
        </select>
      </label>
      <label>
        누가 할지
        <select
          value={worker.by === "level" ? worker.level : worker.by === "bot" ? BOT + worker.bot : ""}
          onChange={(event) => {
            const { value } = event.target;
            if (value.startsWith(BOT)) {
              const id = value.slice(BOT.length);
              const readsOnly = bots.some((other) => other.id === id && other.mode === "ask");
              const level = worker.by === "choice" ? "med" : worker.level;
              onChange({ worker: { by: "bot", bot: id, level }, ...(readsOnly && { mode: "ask" }) });
              return;
            }
            const level = value as Level | "";
            const start = chosen ?? { agent: "claude" as const, model: "", effort: "" };
            onChange({
              worker: level
                ? { by: "level", level }
                : { by: "choice", agent: start.agent, model: start.model, effort: start.effort },
            });
          }}
        >
          {LEVELS.map((level) => (
            <option key={level} value={level}>
              난이도 {LEVEL_NAMES[level]}
            </option>
          ))}
          <option value="">모델 직접 지정</option>
          {worker.by === "bot" && !bot && <option value={BOT + worker.bot}>삭제된 봇</option>}
          {bots.map(({ id, name }) => (
            <option key={id} value={BOT + id}>
              봇 {name}
            </option>
          ))}
        </select>
      </label>
      {worker.by === "bot" && !bot && <p className="flow-error">맡은 봇을 찾지 못했습니다. 다시 골라 주세요.</p>}
      {worker.by === "bot" && bot && !bot.choice && (
        <label>
          난이도
          <select value={worker.level} onChange={(event) => onChange({ worker: { ...worker, level: event.target.value as Level } })}>
            {LEVELS.map((level) => (
              <option key={level} value={level}>
                {LEVEL_NAMES[level]}
              </option>
            ))}
          </select>
        </label>
      )}
      {bot?.mode === "ask" && node.mode === "change" && <p className="flow-error">이 봇은 읽기만 할 수 있습니다.</p>}
      {worker.by === "choice" ? (
        <ChoicePicker
          label="노드"
          space={space}
          mode={node.mode}
          choice={worker}
          onChange={(choice) => onChange({ worker: { by: "choice", ...choice } })}
        />
      ) : chosen ? (
        <div className="flow-row">
          <span className="flow-hint">{describeChoice(chosen, AGENT_NAMES)}</span>
          {!bot?.choice && (
            <button type="button" onClick={onOpenLevels}>
              바꾸기
            </button>
          )}
        </div>
      ) : (
        <div className="flow-unset" role="status">
          <p>
            난이도 {LEVEL_NAMES[worker.level]}에 맡길 모델을 아직 정하지 않았습니다. 추천값은{" "}
            {describeChoice(SUGGESTED_LEVELS[worker.level]!, AGENT_NAMES)}입니다.
          </p>
          <div className="flow-row">
            <button type="button" onClick={onFillLevels}>
              추천값 넣기
            </button>
            <button type="button" onClick={onOpenLevels}>
              모델 고르기
            </button>
          </div>
        </div>
      )}
      {chosen && !agents.includes(chosen.agent) && (
        <p className="flow-error">
          {chosen.agent === "codex" && space === "personal"
            ? "Codex는 파일을 바꾸지 않는다는 보장이 없어 ‘읽고 답하기’에는 쓸 수 없습니다."
            : `${AGENT_NAMES[chosen.agent]}는 이 창에서 쓸 수 없습니다.`}
        </p>
      )}
      {node.mode === "change" && (
        <label>
          확인 명령 (선택)
          <input
            value={node.check}
            placeholder="예: npm test"
            spellCheck={false}
            autoCapitalize="off"
            onChange={(event) => onChange({ check: event.target.value })}
          />
          <span className="flow-hint">명령이 성공해야 완료됩니다. 실패하면 이유를 알려 주고 두 번까지 다시 고치게 합니다.</span>
        </label>
      )}
      <label className="flow-check">
        <input
          type="checkbox"
          checked={bot?.review || (node.review ?? false)}
          disabled={bot?.review}
          onChange={(event) => onChange({ review: event.target.checked })}
        />
        결과를 내가 승인하면 다음으로{bot?.review && " (봇 설정)"}
      </label>
      {others.length > 0 && (
        <fieldset>
          <legend>앞 노드</legend>
          {others.map((other) => {
            const connected = node.after.includes(other.id);
            return (
              <label key={other.id} className="flow-check">
                <input
                  type="checkbox"
                  checked={connected}
                  disabled={!connected && !canConnect(nodes, other.id, node.id)}
                  onChange={() =>
                    onChange({ after: connected ? node.after.filter((id) => id !== other.id) : [...node.after, other.id] })
                  }
                />
                {other.name}
              </label>
            );
          })}
        </fieldset>
      )}
      <button type="button" onClick={onRemove}>
        노드 삭제
      </button>
    </div>
  );
}
