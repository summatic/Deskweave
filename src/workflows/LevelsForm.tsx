import { type FormEvent, useState } from "react";
import { ChoicePicker } from "./ChoicePicker.tsx";
import { LEVEL_NAMES, type Levels, LEVELS, MODELS_READ_ON, SUGGESTED_LEVELS } from "./model.ts";

interface LevelsFormProps {
  space: string;
  levels: Levels;
  onSave(levels: Levels): Promise<void>;
}

/** Which agent, model and effort each difficulty means in this window. */
export function LevelsForm({ space, levels, onSave }: LevelsFormProps) {
  const [draft, setDraft] = useState(levels);
  const [saving, setSaving] = useState(false);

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
    <form className="flow-levels" onSubmit={submit}>
      <h3>난이도별 모델</h3>
      <p className="flow-hint">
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
      <p className="flow-hint">
        {space === "personal"
          ? "Codex는 파일을 수정하는 노드에만 쓸 수 있습니다."
          : "이 창에서는 Claude Code만 쓸 수 있습니다."}{" "}
        모델 목록은 {MODELS_READ_ON}에 각 도구에서 읽었고, 계정에 따라 쓸 수 없는 모델이 있을 수 있습니다. 목록에 없으면 ‘직접 입력’을
        고르세요.
      </p>
      <div className="flow-row">
        <button type="button" onClick={() => setDraft(SUGGESTED_LEVELS)}>
          추천값 넣기
        </button>
        <button disabled={saving}>저장</button>
      </div>
    </form>
  );
}
