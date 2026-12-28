import { invoke } from "@tauri-apps/api/core";
import { type FormEvent, type ReactNode, useState } from "react";
import type { Bot } from "../bots/model.ts";
import type { SpaceInfo } from "../pane.ts";
import { AGENT_NAMES } from "../panes/agents-model.ts";
import { ChoicePicker } from "../workflows/ChoicePicker.tsx";
import { type Level, newId } from "../workflows/model.ts";
import { describeExample, type Example, type Golden, judgedCount, judgesFor, newExample, tidyGolden } from "./model.ts";

const LEVELS: [Level, string][] = [
  ["high", "상"],
  ["med", "중"],
  ["easy", "하"],
];

interface SetFormProps {
  space: SpaceInfo;
  bot: Bot;
  golden: Golden;
  /** Whether it differs from what is saved. */
  changed: boolean;
  /** Whether the bot is on trial right now. */
  busy: boolean;
  onChange(golden: Golden): void;
  onSaved(golden: Golden): void;
  onStart(): Promise<void>;
}

/** The examples of a bot, and who judges. */
export function SetForm({ space, bot, golden, changed, busy, onChange, onSaved, onStart }: SetFormProps) {
  const [working, setWorking] = useState(false);
  const [error, setError] = useState("");
  const [added, setAdded] = useState("");
  const { examples, judge } = golden;
  const judged = judgedCount(golden);
  const act = async (action: () => Promise<void>) => {
    setWorking(true);
    setError("");
    try {
      await action();
    } catch (cause) {
      setError(String(cause));
    } finally {
      setWorking(false);
    }
  };
  const save = (event: FormEvent) => {
    event.preventDefault();
    void act(async () => {
      const tidied = tidyGolden(golden);
      await invoke("golden_save", { bot: bot.id, golden: tidied });
      onSaved(tidied);
    });
  };
  const add = () => {
    const example = newExample(newId());
    setAdded(example.id);
    onChange({ ...golden, examples: [...examples, example] });
  };
  const change = (id: string, part: Partial<Example>) =>
    onChange({ ...golden, examples: examples.map((example) => (example.id === id ? { ...example, ...part } : example)) });
  const own = bot.choice;
  const alike = own !== null && own.agent === judge.agent && own.model === judge.model;

  return (
    <form onSubmit={save}>
      {examples.length === 0 && <p className="muted">아직 예제가 없습니다. 이 봇에게 자주 시키는 일부터 다섯 개쯤 적어 보세요.</p>}
      <div className="golden-list">
        {examples.map((example, index) => (
          <details key={example.id} className="fold" open={example.id === added || undefined}>
            <summary>
              <span className="golden-grow">
                {index + 1}. {example.prompt.trim().split("\n")[0] || "새 예제"}
              </span>
              <small>{describeExample(example)}</small>
            </summary>
            <ExampleFields bot={bot} example={example} onChange={(part) => change(example.id, part)}>
              <button type="button" className="quiet muted" onClick={() => onChange({ ...golden, examples: examples.filter((other) => other !== example) })}>
                예제 빼기
              </button>
            </ExampleFields>
          </details>
        ))}
      </div>
      <div>
        <button type="button" onClick={add}>
          예제 추가
        </button>
      </div>

      <details className="fold" open={golden.folder === "" || undefined}>
        <summary>
          평가 설정 <small>{[!own && `난이도 ${LEVELS.find(([level]) => level === golden.level)?.[1]}`, `심사 ${AGENT_NAMES[judge.agent]}`, golden.folder.split("/").at(-1)].filter(Boolean).join(" · ")}</small>
        </summary>
        <section>
          <label>
            작업 폴더
            <input value={golden.folder} spellCheck={false} required onInvalid={({ currentTarget }) => (currentTarget.closest("details")!.open = true)} onChange={(event) => onChange({ ...golden, folder: event.target.value })} />
            <small className="muted">
              {bot.mode === "change" ? "예제마다 이 Git 저장소의 새 복제본에서 고칩니다. 원본은 바뀌지 않습니다." : "봇이 이 폴더를 읽으며 답합니다."}
            </small>
          </label>
          {!own && (
            <label>
              난이도
              <select value={golden.level} onChange={(event) => onChange({ ...golden, level: event.target.value as Level })}>
                {LEVELS.map(([level, name]) => (
                  <option key={level} value={level}>
                    {name}
                  </option>
                ))}
              </select>
              <small className="muted">이 봇은 난이도에 따라 모델이 달라집니다. 어느 난이도의 모델로 평가할지 고릅니다.</small>
            </label>
          )}
          <div>
            심사 모델
            <ChoicePicker label="심사" space={space.id} mode="change" only={judgesFor(space.id)} choice={judge} onChange={(next) => onChange({ ...golden, judge: next })} />
            <small className="muted">
              기대 답과 심사 기준은 이 AI가 판정하고 이유를 적습니다.
              {alike && " 지금은 봇과 같은 모델입니다. 자기 답에 후할 수 있으니 다른 모델을 권합니다."}
            </small>
          </div>
        </section>
      </details>

      <footer>
        {error && (
          <p className="error golden-grow" role="alert">
            {error}
          </p>
        )}
        {changed ? (
          <button disabled={working}>저장</button>
        ) : (
          examples.length > 0 && (
            <>
              <button type="button" className="primary" disabled={working || busy} onClick={() => act(onStart)}>
                {busy ? "평가하는 중" : "평가 시작"}
              </button>
              <small className="muted">
                저장된 봇 설정으로 봇을 {examples.length}번, 심사를 {judged}번 실행합니다. 그만큼 사용량을 씁니다.
                {bot.mode === "change" && bot.mcp && " 이 봇은 평가 중에도 MCP 도구를 실제로 씁니다."}
              </small>
            </>
          )
        )}
      </footer>
    </form>
  );
}

interface ExampleFieldsProps {
  bot: Bot;
  example: Example;
  onChange(part: Partial<Example>): void;
  children: ReactNode;
}

function ExampleFields({ bot, example, onChange, children }: ExampleFieldsProps) {
  const lines = (text: string) => (text === "" ? [] : text.split("\n"));
  return (
    <section>
      <label>
        봇에게 시킬 말
        <textarea rows={3} value={example.prompt} onChange={(event) => onChange({ prompt: event.target.value })} />
      </label>
      <label>
        기대 답
        <textarea
          rows={3}
          value={example.expected}
          placeholder="좋은 답의 예. 표현이 달라도 핵심이 같으면 통과입니다"
          onChange={(event) => onChange({ expected: event.target.value })}
        />
      </label>
      <label>
        심사 기준
        <textarea
          rows={3}
          value={example.criteria.join("\n")}
          placeholder={"고친 까닭을 한 문장으로 적었다\n원래 뜻을 바꾸지 않았다"}
          onChange={(event) => onChange({ criteria: lines(event.target.value) })}
        />
        <small className="muted">한 줄에 하나씩, 맞다 틀리다로 답할 수 있게 적습니다. 심사 AI가 하나씩 판정합니다.</small>
      </label>
      <div className="golden-pair">
        <label>
          꼭 들어갈 말
          <textarea rows={2} value={example.includes.join("\n")} onChange={(event) => onChange({ includes: lines(event.target.value) })} />
          <small className="muted">한 줄에 하나씩. AI 없이 확인합니다.</small>
        </label>
        <label>
          없어야 할 말
          <textarea rows={2} value={example.excludes.join("\n")} onChange={(event) => onChange({ excludes: lines(event.target.value) })} />
          <small className="muted">한 줄에 하나씩. AI 없이 확인합니다.</small>
        </label>
      </div>
      {(bot.mode === "change" || example.check) && (
        <label>
          확인 명령
          <input
            value={example.check}
            placeholder="예: npm test"
            spellCheck={false}
            autoCapitalize="off"
            onChange={(event) => onChange({ check: event.target.value })}
          />
          <small className="muted">봇이 고친 복제본에서 실행해 성공하면 통과입니다. 읽기만 하는 봇에서는 돌지 않습니다.</small>
        </label>
      )}
      <div className="golden-line">{children}</div>
    </section>
  );
}
