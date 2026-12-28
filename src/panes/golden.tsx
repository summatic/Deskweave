import { invoke } from "@tauri-apps/api/core";
import { useCallback, useEffect, useState } from "react";
import { useBots } from "../bots/store.ts";
import type { Evaluation, Golden, Summary } from "../golden/model.ts";
import { Results } from "../golden/Results.tsx";
import { SetForm } from "../golden/SetForm.tsx";
import { definePane, type PaneProps } from "../pane.ts";
import { usePolling } from "../polling.ts";
import "../golden/golden.css";

interface Params {
  bot: string;
  /** The evaluation to show. The latest without it. */
  run?: string;
  /** What it is compared with. */
  base?: string;
  /** Without it, the results if there are some. */
  view?: "set" | "results";
  /** Changes of the set that are not saved yet. */
  draft?: Golden | null;
}

/** A bot's golden set, and how the bot did on it. */
function GoldenPane({ space, visible, params, setParams, setTitle, open }: PaneProps<Params>) {
  const { bots } = useBots();
  const id = params.bot ?? "";
  const bot = bots?.find((other) => other.id === id);
  const [saved, setSaved] = useState<Golden>();
  const [draft, setDraft] = useState<Golden | null>(params.draft ?? null);
  const [runs, setRuns] = useState<Summary[]>();
  const [error, setError] = useState("");
  const [asked, setAsked] = useState(0);
  const name = bot?.name;
  useEffect(() => setTitle(name ? `평가: ${name}` : "봇 평가"), [setTitle, name]);
  useEffect(() => {
    if (id) invoke<Golden>("golden", { bot: id }).then(setSaved, (cause) => setError(String(cause)));
  }, [id]);
  usePolling(visible && id !== "", `${id} ${asked}`, async (isCurrent) => {
    try {
      const found = await invoke<Summary[]>("golden_runs", { bot: id });
      if (isCurrent()) setRuns(found);
    } catch (cause) {
      if (isCurrent()) setError(String(cause));
    }
  });
  const refresh = useCallback(() => setAsked((count) => count + 1), []);

  if (error) {
    return (
      <p className="empty error" role="alert">
        {error}
      </p>
    );
  }
  if (!bots || !saved || !runs) return <p className="empty">불러오는 중입니다…</p>;
  if (!bot) return <p className="empty">봇을 찾지 못했습니다. 왼쪽에서 봇을 골라 주세요.</p>;

  const view = params.run ? (params.view ?? "results") : (params.view ?? (runs.length > 0 ? "results" : "set"));
  const golden = draft ?? saved;
  const busy = runs.some(({ ended }) => ended === null);
  const start = async () => {
    const { id: run } = await invoke<Evaluation>("golden_start", { bot: id });
    refresh();
    setParams({ view: "results", run, base: undefined });
  };
  const expect = (example: string, answer: string) => {
    if (!golden.examples.some((other) => other.id === example)) {
      setParams({ view: "set" });
      return;
    }
    const next = { ...golden, examples: golden.examples.map((other) => (other.id === example ? { ...other, expected: answer } : other)) };
    setDraft(next);
    setParams({ view: "set", draft: next });
  };

  return (
    <div className="page" onBlur={() => draft && setParams({ draft })}>
      <header className="bar">
        <div className="segments" role="group" aria-label="보기">
          <button aria-pressed={view === "set"} onClick={() => setParams({ view: "set" })}>
            골든셋
            <small>{golden.examples.length}</small>
          </button>
          <button aria-pressed={view === "results"} disabled={runs.length === 0} onClick={() => setParams({ view: "results" })}>
            평가 결과
            <small>{runs.length}</small>
          </button>
        </div>
        <h2 className="bar-title">{bot.name}</h2>
        <button className="quiet" onClick={() => open("bot", { bot: id })}>
          봇 설정
        </button>
      </header>
      <div className="page-body golden">
        {view === "results" && runs.length > 0 ? (
          <Results bot={id} runs={runs} visible={visible} run={params.run} base={params.base} onChoose={setParams} onExpect={expect} refresh={refresh} />
        ) : (
          <SetForm
            space={space}
            bot={bot}
            golden={golden}
            changed={draft !== null}
            busy={busy}
            onChange={setDraft}
            onSaved={(next) => {
              setSaved(next);
              setDraft(null);
              setParams({ draft: null });
            }}
            onStart={start}
          />
        )}
      </div>
    </div>
  );
}

export default definePane<Params>({ title: "봇 평가", key: "bot", listed: false, component: GoldenPane });
