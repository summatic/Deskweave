import { invoke } from "@tauri-apps/api/core";
import { useContext, useState } from "react";
import { type Bot, type BotRecord, copyOf, describeRecord, modelOf } from "../bots/model.ts";
import { pauseBot, useBots } from "../bots/store.ts";
import { elapsed } from "../inbox/items.ts";
import { definePane, type PaneProps } from "../pane.ts";
import { usePolling } from "../polling.ts";
import { StateName } from "../state.tsx";
import { atWork, canStop, type WorkItem } from "../work/items.ts";
import { stopWork } from "../work/listing.ts";
import { WorkContext } from "../work/use-work.ts";
import { type Workflow, newId } from "../workflows/model.ts";
import "../bots/bots.css";

const REFRESH_MS = 5000;

/** Who works on what in this window, and what the user's bots have done. */
function ManagePane({ visible, open, notify }: PaneProps) {
  return (
    <div className="manage">
      <Working open={open} notify={notify} />
      <Bots visible={visible} open={open} notify={notify} />
    </div>
  );
}

function Working({ open, notify }: Pick<PaneProps, "open" | "notify">) {
  const { items, engine, refresh } = useContext(WorkContext);
  const [asking, setAsking] = useState(false);
  const [busy, setBusy] = useState(false);
  const working = atWork(items);
  const stoppable = working.filter(canStop);

  const stop = async (wanted: WorkItem[]) => {
    setBusy(true);
    const results = await Promise.allSettled(wanted.map(stopWork));
    const problems = results.flatMap((result, index) => {
      if (result.status === "rejected") return [`멈추지 못했습니다: ‘${wanted[index].title}’. ${result.reason}`];
      return result.value ? [] : [`이미 멈춰 있습니다: ‘${wanted[index].title}’. 이어서 실행하지 않으면 더 하지 않습니다.`];
    });
    notify(problems.join("\n"));
    setAsking(false);
    setBusy(false);
    refresh();
  };
  return (
    <section aria-label="지금 일하는 에이전트">
      <div className="manage-line">
        <h3>지금 일하는 에이전트</h3>
        {asking && stoppable.length > 0 ? (
          <>
            <span>{stoppable.length}개를 멈출까요? 하던 일은 끝나지 않은 채로 남습니다.</span>
            <button disabled={busy} onClick={() => stop(stoppable)}>
              모두 멈추기
            </button>
            <button autoFocus disabled={busy} onClick={() => setAsking(false)}>
              취소
            </button>
          </>
        ) : (
          stoppable.length > 1 && <button onClick={() => setAsking(true)}>모두 멈추기</button>
        )}
      </div>
      {engine && <p className="note">Evoroute가 응답하지 않아 맡긴 작업은 보이지 않을 수 있습니다.</p>}
      {working.length === 0 && <p className="muted">지금 일하는 에이전트가 없습니다.</p>}
      <ul>
        {working.map((item) => (
          <li key={item.key} className="card" data-state={item.state}>
            <div className="manage-line">
              <span className="manage-name">
                <strong>{item.title}</strong>
                <small>{[item.detail, elapsed(item.at, Date.now())].filter(Boolean).join(" · ")}</small>
              </span>
              <StateName state={item.state!} />
              <button onClick={() => open(item.open.kind, item.open.params)}>열기</button>
              {canStop(item) && (
                <button disabled={busy} aria-label={`${item.title} 멈추기`} onClick={() => stop([item])}>
                  멈추기
                </button>
              )}
            </div>
          </li>
        ))}
      </ul>
      {working.some(({ kind }) => kind === "session") && (
        <p className="muted">터미널에서 직접 켠 에이전트는 터미널을 열어 멈춥니다. ‘모두 멈추기’에도 들어가지 않습니다.</p>
      )}
    </section>
  );
}

interface Known {
  records: BotRecord[];
  workflows: Workflow[];
}

function Bots({ visible, open, notify }: Pick<PaneProps, "visible" | "open" | "notify">) {
  const { bots, problems } = useBots();
  const [known, setKnown] = useState<Known>();
  const [error, setError] = useState("");
  usePolling(
    visible,
    "",
    async (isCurrent) => {
      try {
        const [records, { workflows }] = await Promise.all([
          invoke<BotRecord[]>("bot_records"),
          invoke<{ workflows: Workflow[] }>("workflow_library"),
        ]);
        if (!isCurrent()) return;
        setKnown({ records, workflows });
        setError("");
      } catch (cause) {
        if (isCurrent()) setError(String(cause));
      }
    },
    REFRESH_MS,
  );
  const copy = (bot: Bot) => {
    const id = newId();
    open("bot", { bot: id, draft: copyOf(bot, id, bots!.map(({ name }) => name)) });
  };
  const pause = (bot: Bot, paused: boolean) => pauseBot(bot.id, paused).catch((cause) => notify(String(cause)));

  return (
    <section aria-label="내 봇">
      <div className="manage-line">
        <h3>내 봇</h3>
        <button onClick={() => open("bot", { bot: newId() })}>새 봇 만들기</button>
      </div>
      <p className="muted">쉬는 봇에게는 비서와 리드가 새 일을 맡기지 않습니다. 하던 일과 이미 봇을 넣어 둔 워크플로우는 그대로 돕니다.</p>
      {[...problems, error].filter(Boolean).map((problem) => (
        <p key={problem} className="error" role="alert">
          {problem}
        </p>
      ))}
      {bots?.length === 0 && <p className="muted">아직 만든 봇이 없습니다.</p>}
      <ul>
        {bots?.map((bot) => {
          const used = known?.workflows.filter(({ nodes }) => nodes.some(({ worker }) => worker.by === "bot" && worker.bot === bot.id));
          return (
            <li key={bot.id} className="card">
              <div className="manage-line">
                <span className="manage-name">
                  <strong>{bot.name}</strong>
                  <small>{bot.description}</small>
                </span>
                {bot.paused && <span className="muted">쉬는 중</span>}
                <button onClick={() => open("bot", { bot: bot.id })}>설정</button>
                <button onClick={() => open("golden", { bot: bot.id })}>평가</button>
                <button onClick={() => copy(bot)}>복제</button>
                <button onClick={() => pause(bot, !bot.paused)}>{bot.paused ? "다시 일하기" : "쉬게 하기"}</button>
              </div>
              <small className="muted">
                {[modelOf(bot), bot.mode === "ask" ? "읽기만" : "수정까지", known && describeRecord(known.records.find((it) => it.bot === bot.id), Date.now())]
                  .filter(Boolean)
                  .join(" · ")}
              </small>
              {used && used.length > 0 && <small className="muted">쓰는 워크플로우: {used.map(({ name }) => name).join(", ")}</small>}
            </li>
          );
        })}
      </ul>
    </section>
  );
}

export default definePane({ title: "에이전트 관리", component: ManagePane });
