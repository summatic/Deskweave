import { invoke } from "@tauri-apps/api/core";
import { type ReactNode, useEffect, useState } from "react";
import { TokensUsed } from "../activity/TokensUsed.tsx";
import { useTokens } from "../activity/use-tokens.ts";
import { duration } from "../panes/agents-model.ts";
import { StateMark } from "../state.tsx";
import {
  agreement,
  CHANGE_NAMES,
  changeOf,
  errorOf,
  type Evaluation,
  isJudged,
  type Mark,
  modelName,
  sameJudge,
  score,
  settingsChanged,
  stateOf,
  type Summary,
  type Trial,
  verdictName,
  verdictOf,
} from "./model.ts";

const time = new Intl.DateTimeFormat("ko-KR", { dateStyle: "short", timeStyle: "short" });

interface ResultsProps {
  bot: string;
  /** Newest first. */
  runs: Summary[];
  visible: boolean;
  run?: string;
  /** An earlier one to compare with. The one before it without this, and none if it is empty. */
  base?: string;
  onChoose(choice: { run?: string; base?: string }): void;
  /** Takes an answer over as the expected one. */
  onExpect(example: string, answer: string): void;
  refresh(): void;
}

/** Reads an evaluation again whenever its line in the list has changed. */
function useEvaluation(bot: string, summary: Summary | undefined) {
  const [evaluation, setEvaluation] = useState<Evaluation>();
  const [error, setError] = useState("");
  const key = JSON.stringify(summary);
  useEffect(() => {
    if (!summary) {
      setEvaluation(undefined);
      return;
    }
    let current = true;
    invoke<Evaluation>("golden_run", { bot, id: summary.id }).then(
      (found) => {
        if (!current) return;
        setEvaluation(found);
        setError("");
      },
      (cause) => current && setError(String(cause)),
    );
    return () => {
      current = false;
    };
  }, [bot, key]);
  return { evaluation: evaluation?.id === summary?.id ? evaluation : undefined, setEvaluation, error, setError };
}

export function Results({ bot, runs, visible, run, base, onChoose, onExpect, refresh }: ResultsProps) {
  const shown = runs.find(({ id }) => id === run) ?? runs[0];
  const earlier = runs.slice(runs.indexOf(shown) + 1);
  const usual = earlier.find(({ stopped, ended }) => ended !== null && !stopped);
  const compared = base === "" ? undefined : (earlier.find(({ id }) => id === base) ?? usual);
  const { evaluation, setEvaluation, error, setError } = useEvaluation(bot, shown);
  const { evaluation: before } = useEvaluation(bot, compared);
  const attempts = evaluation?.trials.flatMap(({ attempt, ms }) => (attempt ? [{ id: attempt, finished_at: ms ?? 0 }] : [])) ?? [];
  const tokens = useTokens(attempts, visible);

  const act = async (command: string, args: object = {}) => {
    try {
      setEvaluation(await invoke<Evaluation>(command, { bot, id: shown.id, ...args }));
      setError("");
      refresh();
    } catch (cause) {
      setError(String(cause));
    }
  };
  const label = (summary: Summary) => `${time.format(summary.begun)} · ${modelName(summary.choice)} · ${summary.passed}/${summary.total}`;
  const unjudged = evaluation?.trials.some(({ state }) => state === "unjudged") && shown.ended !== null;

  return (
    <>
      <div className="golden-line">
        <select aria-label="평가" value={shown.id} onChange={(event) => onChoose({ run: event.target.value, base: undefined })}>
          {runs.map((summary) => (
            <option key={summary.id} value={summary.id}>
              {label(summary)}
              {summary.stopped && " (멈춤)"}
            </option>
          ))}
        </select>
        {earlier.length > 0 && (
          <select aria-label="비교할 평가" value={compared?.id ?? ""} onChange={(event) => onChoose({ run: shown.id, base: event.target.value })}>
            <option value="">비교 안 함</option>
            {earlier.map((summary) => (
              <option key={summary.id} value={summary.id}>
                {label(summary)}
              </option>
            ))}
          </select>
        )}
        {shown.ended === null && <button onClick={() => act("golden_stop")}>멈추기</button>}
        {unjudged && <button onClick={() => act("golden_judge_again")}>못 한 심사 다시 하기</button>}
      </div>
      {error && (
        <p className="error" role="alert">
          {error}
        </p>
      )}
      {evaluation && (
        <>
          <Overview summary={shown} evaluation={evaluation} compared={compared} before={before} />
          <div className="golden-list">
            {evaluation.trials.map((trial, index) => (
              <TrialView
                key={`${evaluation.id} ${trial.example.id}`}
                index={index}
                trial={trial}
                before={before}
                tokens={trial.attempt ? tokens.get(trial.attempt) : null}
                onMark={(mark, own) => act("golden_mark", { example: trial.example.id, mark, own })}
                onExpect={onExpect}
              />
            ))}
          </div>
        </>
      )}
    </>
  );
}

interface OverviewProps {
  summary: Summary;
  evaluation: Evaluation;
  compared?: Summary;
  before?: Evaluation;
}

function Overview({ summary, evaluation, compared, before }: OverviewProps) {
  const { trials, judge } = evaluation;
  const count = (wanted: string) => trials.filter((trial) => verdictOf(trial) === wanted).length;
  const changed = (wanted: string) => (before ? trials.filter((trial) => changeOf(trial, before) === wanted).length : 0);
  const [unsure, skipped] = [count("unsure"), count("none")];
  const { same, all } = agreement(evaluation);
  const settings = before && settingsChanged(before, evaluation);
  return (
    <section>
      <strong>
        {summary.ended === null ? `${summary.total}개 중 ${summary.over}개 끝남, ${summary.passed}개 통과` : score(summary)}
        {compared && ` (전에는 ${score(compared)})`}
      </strong>
      {summary.ended === null && (
        <div className="progress" aria-hidden="true">
          {trials.map((trial) => (
            <span key={trial.example.id} data-state={stateOf(trial)} />
          ))}
        </div>
      )}
      {summary.problem && <p className="note">{summary.problem}</p>}
      {unsure > 0 && <p className="note">{unsure}개는 심사 AI가 판정하지 못했습니다. 답을 보고 직접 정해 주세요.</p>}
      {skipped > 0 && <p className="muted">{skipped}개는 실행하지 못했습니다. 봇의 잘못이 아니라서 실패로 보지 않습니다.</p>}
      {settings && (
        <p>
          새로 실패 {changed("broken")}개, 새로 통과 {changed("fixed")}개.{" "}
          {settings.length > 0 ? `그 사이 바뀐 설정: ${settings.join(", ")}.` : "그 사이 봇 설정은 바뀌지 않았습니다. 같은 설정에서도 답은 조금씩 달라집니다."}
          {!sameJudge(before, evaluation) && " 심사 모델이 달라서 점수를 그대로 견주기 어렵습니다."}
        </p>
      )}
      <p className="muted">
        심사 {modelName(judge)}
        {all > 0 ? ` · 내가 확인한 판정 ${all}개 중 ${same}개가 나와 같음` : " · 판정이 맞는지 몇 개 직접 확인하면 심사를 얼마나 믿을지 알 수 있습니다"}
      </p>
    </section>
  );
}

interface TrialViewProps {
  index: number;
  trial: Trial;
  before?: Evaluation;
  tokens: Parameters<typeof TokensUsed>[0]["tokens"];
  onMark(mark: number, own: boolean | null): void;
  onExpect(example: string, answer: string): void;
}

function TrialView({ index, trial, before, tokens, onMark, onExpect }: TrialViewProps) {
  const { example, answer, changes, marks, ms } = trial;
  const earlier = before?.trials.find((other) => other.example.id === example.id);
  const change = before ? CHANGE_NAMES[changeOf(trial, before)] : "";
  const error = errorOf(trial);
  return (
    <details className="fold">
      <summary>
        <StateMark state={stateOf(trial)} />
        <span className="golden-grow">
          {index + 1}. {example.prompt.trim().split("\n")[0]}
        </span>
        <small>{[change, verdictName(trial)].filter(Boolean).join(" · ")}</small>
      </summary>
      <section>
        {error && <p className="error">{error}</p>}
        {marks.length > 0 && (
          <ul className="golden-marks">
            {marks.map((mark, at) => (
              <li key={at}>
                <MarkView mark={mark} onOwn={(own) => onMark(at, own)} />
              </li>
            ))}
          </ul>
        )}
        <Text title="시킨 말" text={example.prompt} />
        {example.expected && <Text title="기대 답" text={example.expected} />}
        {answer && (
          <Text title="봇의 답" text={answer}>
            <small className="muted">
              {ms !== null && duration(0, ms, 0)}
              <TokensUsed tokens={tokens} />
            </small>
            <button className="quiet" onClick={() => onExpect(example.id, answer)}>
              이 답을 기대 답으로
            </button>
          </Text>
        )}
        {changes && <Text title="바꾼 코드" text={changes} />}
        {earlier?.answer && (
          <details className="fold">
            <summary>
              전 평가의 답 <small>{verdictName(earlier)}</small>
            </summary>
            <pre className="code">{earlier.answer}</pre>
          </details>
        )}
      </section>
    </details>
  );
}

function Text({ title, text, children }: { title: string; text: string; children?: ReactNode }) {
  return (
    <div>
      <div className="golden-line">
        <strong className="golden-grow">{title}</strong>
        {children}
      </div>
      <pre className="code">{text}</pre>
    </div>
  );
}

const MARKS: Record<Mark["by"], string> = {
  includes: "꼭 들어갈 말",
  excludes: "없어야 할 말",
  command: "확인 명령",
  expected: "기대 답과 핵심이 같다",
  judge: "",
};

/** One mark. The judge's can be confirmed or overruled. */
function MarkView({ mark, onOwn }: { mark: Mark; onOwn(own: boolean | null): void }) {
  const { by, what, passed, reason, own } = mark;
  const said = passed === null ? "판정 못 함" : passed ? "통과" : "실패";
  const choice = (value: boolean, name: string) => (
    <button aria-pressed={own === value} onClick={() => onOwn(own === value ? null : value)}>
      {name}
    </button>
  );
  return (
    <>
      <div className="golden-line">
        <StateMark state={passed === null ? "feedback" : passed ? "done" : "failed"} />
        <span className="golden-grow">{by === "judge" ? what : by === "expected" ? MARKS[by] : `${MARKS[by]}: ${what}`}</span>
        <small className="muted">
          {isJudged(mark) && "심사: "}
          {said}
        </small>
        {isJudged(mark) && (
          <span className="golden-line" role="group" aria-label="내 판정">
            {choice(true, "통과")}
            {choice(false, "실패")}
          </span>
        )}
      </div>
      {reason && <p className="muted">{reason}</p>}
    </>
  );
}
