import { invoke } from "@tauri-apps/api/core";
import { type ReactNode, useEffect, useState } from "react";
import { definePane, type PaneProps } from "../pane.ts";
import { usePolling } from "../polling.ts";
import { StateMark, StateName } from "../state.tsx";
import { restoreWork, useListing } from "../work/listing.ts";
import { AGENT_NAMES, duration, failureName } from "./agents-model.ts";
import {
  type Entry,
  type Found,
  groupWorks,
  type Named,
  nodeState,
  notRun,
  type Past,
  type PastAttempt,
  type PastNode,
  type Period,
  PERIODS,
  placeOf,
  spanOf,
} from "./records-model.ts";
import "./records.css";

/** To show the past of one item of the work list from another pane, call `open("records", { work })` with its key. */
export interface RecordsParams {
  work: string;
  node: string;
  period: Period;
  from: string;
  to: string;
  words: string;
  entry: string;
  /** Shows the items that were taken off the work list instead. */
  removed: boolean;
}

const REFRESH_MS = 5000;
const TYPING_MS = 250;
const NONE: Found = { entries: [], more: false, works: [], nodes: [] };
const when = new Intl.DateTimeFormat("ko-KR", { dateStyle: "medium", timeStyle: "short" });

const ACTIONS = { approve: "승인", reject: "반려", revise: "수정 지시", answer: "답변", retry: "다시 시도" };
const KINDS: [string, string][] = [
  ["task:", "비서가 맡긴 일"],
  ["workflow:", "워크플로우"],
  ["mission:", "맡긴 작업"],
  ["document:", "문서"],
];

function RecordsPane({ visible, params, setParams, open, notify }: PaneProps<RecordsParams>) {
  const { work = "", node = "", period = "all", from = "", to = "", words = "", entry = "", removed = false } = params;
  const [typed, setTyped] = useState(words);
  const [found, setFound] = useState<Found | null>(null);
  const [error, setError] = useState("");
  /** The workflows' names of today. The records have those of their time. */
  const [names, setNames] = useState<ReadonlyMap<string, string>>(new Map());
  const listing = useListing();

  useEffect(() => {
    if (!visible) return;
    invoke<{ workflows: Named[] }>("workflow_library").then(
      ({ workflows }) => setNames(new Map(workflows.map(({ id, name }) => [`workflow:${id}`, name]))),
      // The names of the records are still there.
      () => {},
    );
  }, [visible]);

  useEffect(() => {
    const timer = setTimeout(() => typed !== words && setParams({ words: typed }), TYPING_MS);
    return () => clearTimeout(timer);
  }, [typed, words, setParams]);

  const query = { work, node, words: words.normalize("NFC"), ...spanOf(period, from, to, new Date()) };
  usePolling(
    visible && !removed,
    JSON.stringify(query),
    async (isCurrent) => {
      try {
        const next = await invoke<Found>("past_works", { query });
        if (!isCurrent()) return;
        setFound(next);
        setError("");
      } catch (cause) {
        if (isCurrent()) setError(String(cause));
      }
    },
    REFRESH_MS,
  );

  const { entries, more, works, nodes } = found ?? NONE;
  const hidden = listing.filter((listed) => listed.hidden !== null);
  const selected = entries.find(({ id }) => id === entry) ?? entries[0];
  const restore = async (key: string) => {
    try {
      await restoreWork(key);
    } catch (cause) {
      notify(String(cause));
    }
  };

  return (
    <div className="records">
      <header className="bar">
        <input
          type="search"
          aria-label="기록 찾기"
          placeholder="지시, 결과, 코멘트에서 찾기"
          value={typed}
          disabled={removed}
          onChange={(event) => setTyped(event.target.value)}
        />
        <select
          aria-label="워크플로우"
          value={work}
          disabled={removed}
          onChange={(event) => setParams({ work: event.target.value, node: "" })}
        >
          <option value="">모든 작업</option>
          {groupWorks(works, names).map((group) => (
            <optgroup key={group.name} label={group.name}>
              {group.works.map(({ id, name }) => (
                <option key={id} value={id}>
                  {name}
                </option>
              ))}
            </optgroup>
          ))}
        </select>
        {/* Only a chosen work has nodes to choose from. */}
        {nodes.length > 0 && (
          <select
            aria-label="노드"
            value={node}
            disabled={removed}
            onChange={(event) => setParams({ node: event.target.value })}
          >
            <option value="">모든 노드</option>
            {nodes.map(({ id, name }) => (
              <option key={id} value={id}>
                {name}
              </option>
            ))}
          </select>
        )}
        <select
          aria-label="기간"
          value={period}
          disabled={removed}
          onChange={(event) => setParams({ period: event.target.value as Period })}
        >
          {Object.entries(PERIODS).map(([id, name]) => (
            <option key={id} value={id}>
              {name}
            </option>
          ))}
        </select>
        {period === "own" && (
          <span className="records-dates">
            <input type="date" aria-label="시작 날짜" value={from} max={to || undefined} onChange={(event) => setParams({ from: event.target.value })} />
            ~
            <input type="date" aria-label="끝 날짜" value={to} min={from || undefined} onChange={(event) => setParams({ to: event.target.value })} />
          </span>
        )}
        <button aria-pressed={removed} onClick={() => setParams({ removed: !removed })}>
          삭제한 항목 {hidden.length > 0 && hidden.length}
        </button>
      </header>
      {error && (
        <p className="records-message error" role="alert">
          {error}
        </p>
      )}
      {removed ? (
        <ul className="records-removed" aria-label="삭제한 항목">
          {hidden.length === 0 && <li className="records-message">작업 목록에서 삭제한 항목이 없습니다.</li>}
          {hidden.map(({ item, name, title, hidden }) => (
            <li key={item}>
              <span className="records-title">
                {name ?? title}
                <small>
                  {KINDS.find(([kind]) => item.startsWith(kind))?.[1]} · {when.format(hidden!)}에 삭제
                </small>
              </span>
              <button onClick={() => restore(item)}>목록에 되돌리기</button>
            </li>
          ))}
        </ul>
      ) : (
        <div className="records-body">
          <ul className="records-list" aria-label="기록">
            {entries.map((item) => (
              <li key={item.id}>
                <Row item={item} selected={item === selected} onSelect={() => setParams({ entry: item.id })} />
              </li>
            ))}
            {more && <li className="records-message">최근 {entries.length}개만 보입니다. 기간이나 검색어로 좁혀 주세요.</li>}
            {found && entries.length === 0 && (
              <li className="records-message">
                {works.length > 0 ? "조건에 맞는 기록이 없습니다." : "아직 기록이 없습니다. 작업이 끝나면 여기에 남습니다."}
              </li>
            )}
          </ul>
          {selected && (
            <Detail
              key={selected.id}
              id={selected.id}
              node={node}
              visible={visible}
              onOpen={open}
              onRestore={hidden.some(({ item }) => item === selected.work) ? () => restore(selected.work) : undefined}
            />
          )}
        </div>
      )}
    </div>
  );
}

function Row({ item, selected, onSelect }: { item: Entry; selected: boolean; onSelect(): void }) {
  return (
    <button className="quiet row" aria-pressed={selected} title={item.title} onClick={onSelect}>
      <span className="records-title">
        {item.title}
        <small>{[item.pass && `${item.pass}회차`, when.format(item.begun)].filter(Boolean).join(" · ")}</small>
        {item.detail && <small>{item.detail}</small>}
      </span>
      <StateMark state={item.state} />
    </button>
  );
}

interface DetailProps {
  id: string;
  /** The node that the user looks for, or an empty text. */
  node: string;
  visible: boolean;
  onOpen(kind: string, params: object): void;
  onRestore?: () => void;
}

function Detail({ id, node, visible, onOpen, onRestore }: DetailProps) {
  const [past, setPast] = useState<Past | null>(null);
  const [error, setError] = useState("");
  usePolling(
    visible,
    id,
    async (isCurrent) => {
      try {
        const next = await invoke<Past>("past_work", { id });
        if (!isCurrent()) return;
        setPast(next);
        setError("");
      } catch (cause) {
        if (isCurrent()) setError(String(cause));
      }
    },
    REFRESH_MS,
  );
  if (!past) return <p className={error ? "records-message error" : "records-message"}>{error || "불러오는 중입니다…"}</p>;

  const { entry, order, run, report, artifact, remark, applied } = past;
  const place = placeOf(past);
  const folder = order?.folder ?? run?.folder;
  const request = order?.instruction ?? run?.request;
  const nodes = run?.nodes ?? [];
  return (
    <article className="records-detail">
      <h2>{entry.title}</h2>
      <p className="muted">
        <StateName state={entry.state} />
        {entry.pass && <span>{entry.pass}회차</span>}
        <span>{when.format(entry.begun)}</span>
        <span>{entry.ended !== null && duration(entry.begun, entry.ended, 0)}</span>
        {place && <button onClick={() => onOpen(place.kind, place.params)}>작업 열기</button>}
        {onRestore && <button onClick={onRestore}>목록에 되돌리기</button>}
      </p>
      {!report && entry.detail && <p className="error">{entry.detail}</p>}

      {(request || folder || order) && (
        <Section title="지시">
          {request && <pre>{request}</pre>}
          {order?.brief && (
            <>
              <h4>비서가 덧붙인 배경</h4>
              <pre>{order.brief}</pre>
            </>
          )}
          <Lines title="지켜야 할 조건" lines={order?.constraints} />
          <Lines title="하지 않을 것" lines={order?.exclusions} />
          {folder && <p className="muted">{folder}</p>}
        </Section>
      )}

      <Section title="노드">
        {nodes.length === 0 && (
          <p className="muted">
            {entry.state === "running" || entry.state === "waiting" ? "실행이 끝나면 여기에 남습니다." : "남은 노드 기록이 없습니다."}
          </p>
        )}
        {nodes.map((item) => (
          // Another choice of a node opens that one, also after the user has folded some.
          <Node
            key={`${item.id} ${node}`}
            node={item}
            open={node ? item.id === node : nodes.length === 1 || (nodeState(item.status) === "failed" && item.attempts.length > 0)}
          />
        ))}
      </Section>

      {report && (
        <Section title="결과">
          <p>{report.conclusion}</p>
          {artifact && <button onClick={() => onOpen("artifacts", { path: artifact })}>{report.artifact.title}</button>}
          <details>
            <summary>그때의 결과 전문</summary>
            <pre>{report.artifact.body}</pre>
          </details>
          <Lines title="확인한 것" lines={report.verification.map(({ what, criterion, result }) => `${what}: ${result} (기준: ${criterion})`)} />
          <Lines title="확인하지 못한 것" lines={report.limits} />
          {report.feedback && <Lines title="물은 것" lines={[report.feedback.question]} />}
          <Lines title="다음 행동" lines={[report.next]} />
        </Section>
      )}

      {remark && (
        <Section title="내 결정">
          <p>
            {ACTIONS[remark.action]} <span className="muted">{when.format(remark.at)}</span>
          </p>
          {remark.comment && <pre>{remark.comment}</pre>}
          {applied !== null && <p className="muted">{when.format(applied)}에 원본 프로젝트에 적용했습니다.</p>}
        </Section>
      )}
    </article>
  );
}

function Section({ title, children }: { title: string; children: ReactNode }) {
  return (
    <section>
      <h3>{title}</h3>
      {children}
    </section>
  );
}

function Lines({ title, lines = [] }: { title: string; lines?: string[] }) {
  if (lines.length === 0) return null;
  return (
    <>
      <h4>{title}</h4>
      <ul>
        {lines.map((line, index) => (
          <li key={index}>{line}</li>
        ))}
      </ul>
    </>
  );
}

function Node({ node, open }: { node: PastNode; open: boolean }) {
  const last = node.attempts.at(-1);
  const missing = notRun(node);
  return (
    <details className="records-node" open={open}>
      <summary>
        <StateMark state={nodeState(node.status)} />
        <strong>{node.name}</strong>
        {last && <span className="muted">{describeAttempt(last)}</span>}
      </summary>
      {missing && <p className="muted">{missing}</p>}
      {node.prompt && (
        <>
          <h4>맡긴 일</h4>
          <pre>{node.prompt}</pre>
        </>
      )}
      {node.after.length > 0 && <p className="muted">{node.after.map((name) => `‘${name}’`).join(", ")}의 결과를 받았습니다.</p>}
      {node.questions.map(({ id, asked, question, answer }) => (
        <div key={id}>
          <h4>
            질문 <span className="muted">{when.format(asked)}</span>
          </h4>
          <pre>{question}</pre>
          <p>{answer === null ? "답하지 않았습니다." : `내 답: ${answer}`}</p>
        </div>
      ))}
      {last && <Attempt attempt={last} />}
      {node.review && (
        <p>
          내 결정: {ACTIONS[node.review.verdict]} {node.review.note}
        </p>
      )}
      {node.attempts.slice(0, -1).map((attempt, index) => (
        <details key={attempt.id}>
          <summary>
            {index + 1}번째 시도 <span className="muted">{describeAttempt(attempt)}</span>
          </summary>
          <Attempt attempt={attempt} />
        </details>
      ))}
    </details>
  );
}

function describeAttempt({ agent, model, effort, begun, ended }: PastAttempt): string {
  return [AGENT_NAMES[agent] ?? agent, model, effort, ended !== null && duration(begun, ended, 0)].filter(Boolean).join(" · ");
}

function Attempt({ attempt: { failure, checks, output } }: { attempt: PastAttempt }) {
  const commands = checks.filter(({ type }) => type === "command");
  return (
    <>
      {failure && <p className="error">{failureName(failure)}</p>}
      {commands.map(({ verdict, evidence }, index) => (
        <div key={index}>
          <h4>확인 명령 {verdict === "pass" ? "통과" : "실패"}</h4>
          {verdict !== "pass" && evidence && <pre>{evidence}</pre>}
        </div>
      ))}
      {output && (
        <>
          <h4>결과</h4>
          <pre>{output}</pre>
        </>
      )}
    </>
  );
}

/** The host is what the narrow layout measures. */
export default definePane<RecordsParams>({
  title: "지난 기록",
  component: (props) => (
    <div className="records-host">
      <RecordsPane {...props} />
    </div>
  ),
});
