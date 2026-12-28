import { type FormEvent, type ReactNode, useId, useState } from "react";
import { ChoicePicker } from "./ChoicePicker.tsx";
import { LEVEL_NAMES, type Levels, LEVELS, SUGGESTED_LEVELS } from "./model.ts";

interface LevelsFormProps {
  space: string;
  levels: Levels;
  onSave(levels: Levels): Promise<void>;
  /** What stands above the form. */
  children?: ReactNode;
}

/** Which agent, model and effort each difficulty means in this window. */
export function LevelsForm({ space, levels, onSave, children }: LevelsFormProps) {
  const [draft, setDraft] = useState(levels);
  const [ownWay, setOwnWay] = useState(Boolean(levels.way));
  const [saving, setSaving] = useState(false);
  const id = useId();

  const submit = async (event: FormEvent) => {
    event.preventDefault();
    setSaving(true);
    try {
      await onSave(draft);
    } finally {
      setSaving(false);
    }
  };
  return (
    <>
      <header className="bar">
        <h3 className="bar-title">난이도별 모델</h3>
        <button onClick={() => setDraft({ ...draft, ...SUGGESTED_LEVELS })}>추천값 넣기</button>
        <button className="primary" form={id} disabled={saving}>저장</button>
      </header>
      <div className="flow-page">
        {children}
        <form id={id} className="flow-levels" onSubmit={submit}>
          <p className="muted">
            노드에 난이도를 정하면 여기서 고른 에이전트와 모델이 맡습니다. 바꾸면 이 창의 모든 워크플로우에 다음 실행부터 적용됩니다.
          </p>
          {LEVELS.map((level) => (
            <div key={level} className="flow-level">
              <strong>{LEVEL_NAMES[level]}</strong>
              <ChoicePicker
                label={`난이도 ${LEVEL_NAMES[level]}`}
                space={space}
                mode={null}
                choice={draft[level]}
                onChange={(choice) => setDraft({ ...draft, [level]: choice })}
              />
            </div>
          ))}
          <p className="muted">
            {space === "personal"
              ? "Codex는 파일을 수정하는 노드에만 쓸 수 있습니다."
              : "이 창에서는 Claude Code만 쓸 수 있습니다."}{" "}
            모델 목록은 이 창에 로그인한 도구에서 읽습니다. 목록에 없는 모델은 ‘직접 입력’으로 넣습니다.
          </p>
          <h3>코드를 고치는 방식</h3>
          <p className="muted">
            수정하는 노드에 함께 전달합니다. 기본은 pstack의 원칙을 옮긴 것으로, 난이도가 높을수록 자세합니다. 봇은 자기 지시문을 따릅니다.
          </p>
          <select
            aria-label="코드를 고치는 방식"
            value={ownWay ? "own" : draft.way === undefined ? "default" : "none"}
            onChange={({ target: { value } }) => {
              setOwnWay(value === "own");
              setDraft({ ...draft, way: value === "default" ? undefined : "" });
            }}
          >
            <option value="default">기본 (pstack)</option>
            <option value="own">직접 적기</option>
            <option value="none">쓰지 않음</option>
          </select>
          {ownWay && (
            <textarea
              aria-label="직접 적은 방식"
              placeholder="예: 테스트를 먼저 쓰고, 함수는 짧게 나눕니다."
              rows={5}
              required
              value={draft.way ?? ""}
              onChange={(event) => setDraft({ ...draft, way: event.target.value })}
            />
          )}
        </form>
      </div>
    </>
  );
}
