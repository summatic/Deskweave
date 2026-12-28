import { invoke } from "@tauri-apps/api/core";
import { type FormEvent, useEffect, useState } from "react";
import { BranchIcon } from "../icons.tsx";
import type { Task } from "../secretary/model.ts";
import { fixChecks, publish } from "../secretary/store.ts";
import { type Place, checksText, describe, type Published, publishTokenUrl, type PullState } from "./model.ts";
import "./publish.css";

const LOOK_MS = 60_000;

const openLink = (url: string) => invoke("open_link", { url });

/** What happens to changes after they went into the original project: a commit, a pull request and its checks. */
export function Publish({ task }: { task: Task }) {
  const [open, setOpen] = useState(false);
  const [error, setError] = useState("");
  const { published, result } = task;
  const waits = !!result?.applied && !result.pushed;
  if (!published && !waits) return null;
  const run = (action: Promise<unknown>) => void action.then(() => setError(""), (reason) => setError(String(reason)));
  return (
    <section className="publish">
      {published?.pull && <PullLine task={task} published={published} waits={waits} run={run} />}
      {waits && !open && (
        <div>
          <span className="muted">{result.committed ? `${published!.branch} 브랜치에 커밋했습니다.` : "원본 폴더에 적용했습니다."}</span>
          <button onClick={() => setOpen(true)}>
            {published?.pull && !published.pull.ended ? "PR에 올리기" : result.committed ? "PR 만들기" : "커밋하고 PR 만들기"}
          </button>
        </div>
      )}
      {waits && open && <PublishForm task={task} onClose={() => setOpen(false)} run={run} />}
      {error && (
        <p className="error" role="alert">
          {error}
        </p>
      )}
    </section>
  );
}

interface PullLineProps {
  task: Task;
  published: Published;
  /** Whether changes are not on the pull request yet. */
  waits: boolean;
  run(action: Promise<unknown>): void;
}

function PullLine({ task, published, waits, run }: PullLineProps) {
  const pull = published.pull!;
  const [state, setState] = useState<PullState>();
  const [problem, setProblem] = useState("");
  const [busy, setBusy] = useState(false);
  useEffect(() => {
    if (pull.ended) return;
    let stopped = false;
    let timer = 0;
    const look = async () => {
      try {
        const next = await invoke<PullState>("task_pull", { task: task.id });
        if (stopped) return;
        setState(next);
        setProblem("");
      } catch (reason) {
        if (stopped) return;
        setProblem(String(reason));
      }
      timer = window.setTimeout(look, LOOK_MS);
    };
    void look();
    return () => {
      stopped = true;
      window.clearTimeout(timer);
    };
    // Each push gets checks of its own.
  }, [task.id, pull.ended, published.commit, published.pushed]);

  const checks = state?.checks ?? [];
  const failed = checks.filter((check) => check.state === "failed");
  return (
    <>
      <div>
        <button className="quiet" onClick={() => run(openLink(pull.url))}>
          <BranchIcon /> PR #{pull.number}
        </button>
        <span className="muted">
          {pull.ended === "merged" && "합쳐졌습니다"}
          {pull.ended === "closed" && "합치지 않고 닫혔습니다"}
          {!pull.ended && state && checksText(checks)}
        </span>
        {failed.length > 0 && !waits && (task.state === "done" || task.state === "failed") && (
          <button
            disabled={busy}
            title="실패한 기록을 읽고 고칩니다. 고친 것은 승인한 뒤에 PR에 올립니다"
            onClick={() => {
              setBusy(true);
              run(fixChecks(task.id).finally(() => setBusy(false)));
            }}
          >
            실패한 검사 고치게 하기
          </button>
        )}
      </div>
      {failed.length > 0 && (
        <ul>
          {failed.map(({ name, url }, at) => (
            <li key={at}>
              {name}{" "}
              {url && (
                <button className="quiet" onClick={() => run(openLink(url))}>
                  기록 보기
                </button>
              )}
            </li>
          ))}
        </ul>
      )}
      {!pull.ended && problem && <p className="muted">PR의 상태를 읽지 못했습니다. {problem}</p>}
    </>
  );
}

interface PublishFormProps {
  task: Task;
  onClose(): void;
  run(action: Promise<unknown>): void;
}

function PublishForm({ task, onClose, run }: PublishFormProps) {
  const [place, setPlace] = useState<Place>();
  const [fields, setFields] = useState({ branch: "", title: task.title, base: "", body: describe(task.result!) });
  const [busy, setBusy] = useState(false);
  const set = (change: Partial<typeof fields>) => setFields((before) => ({ ...before, ...change }));
  const look = async () => {
    const next = await invoke<Place>("task_publish_place", { task: task.id });
    setPlace(next);
    return next;
  };
  useEffect(() => {
    run(
      look().then(({ branch, shared, suggested, base }) =>
        // New work does not belong on a branch that others share.
        set({ branch: branch && !shared ? branch : suggested, base: base ?? "" }),
      ),
    );
  }, [task.id]);
  if (!place) return <p className="muted">프로젝트를 읽고 있습니다…</p>;

  const pull = task.published?.pull;
  const known = pull && !pull.ended && task.published?.branch === fields.branch.trim() ? pull : undefined;
  const send = async (withPull: boolean) => {
    const { branch, title, base, body } = fields;
    setBusy(true);
    const sent = publish(task.id, { branch, title, pull: withPull ? { repo: place.repo!, base, body } : null });
    run(sent.then(() => withPull && onClose()).finally(() => setBusy(false)));
  };
  const submit = (event: FormEvent) => {
    event.preventDefault();
    void send(place.repo !== null);
  };
  // Its own commit, if it has one already, is no surprise.
  const others = place.ahead - (task.result!.committed ? 1 : 0);
  const incomplete = fields.branch.trim() === "" || fields.title.trim() === "";
  return (
    <>
      <form onSubmit={submit}>
        <p className="muted">
          승인한 변경만 커밋하고 폴더의 다른 변경은 그대로 둡니다. Git 훅은 실행하지 않습니다.
          {others > 0 && !known && ` 이 브랜치에 있던 커밋 ${others}개도 PR에 함께 들어갑니다.`}
        </p>
        <label>
          브랜치
          <input value={fields.branch} onChange={(event) => set({ branch: event.target.value })} />
        </label>
        <label>
          제목
          <input value={fields.title} onChange={(event) => set({ title: event.target.value })} />
        </label>
        {place.repo && !known && (
          <>
            <label>
              합칠 브랜치
              <input value={fields.base} onChange={(event) => set({ base: event.target.value })} />
            </label>
            <label>
              설명
              <textarea rows={6} value={fields.body} onChange={(event) => set({ body: event.target.value })} />
            </label>
          </>
        )}
        <p className="muted">
          {place.repo
            ? `${place.repo}에 올립니다. 이 저장소를 볼 수 있는 사람은 모두 봅니다.`
            : "origin이 GitHub 저장소가 아니라서 커밋만 할 수 있습니다."}
        </p>
        <div>
          {place.repo && (
            <button disabled={busy || incomplete || !place.connected || (!known && fields.base.trim() === "")}>
              {busy ? "올리는 중…" : known ? `PR #${known.number}에 올리기` : "PR 만들기"}
            </button>
          )}
          {!task.result!.committed && (
            <button type="button" className={place.repo ? undefined : "primary"} disabled={busy || incomplete} onClick={() => void send(false)}>
              커밋만 하기
            </button>
          )}
          <button type="button" className="quiet" disabled={busy} onClick={onClose}>
            닫기
          </button>
          {place.repo && place.connected && (
            <button type="button" className="quiet muted" disabled={busy} onClick={() => run(invoke("publish_disconnect").then(look))}>
              쓰기 토큰 지우기
            </button>
          )}
        </div>
      </form>
      {place.repo && !place.connected && <Token repo={place.repo} run={run} onDone={look} />}
    </>
  );
}

/** Asked for only here, because everything else on GitHub works with a token that can only read. */
function Token({ repo, run, onDone }: { repo: string; run: PublishFormProps["run"]; onDone(): Promise<unknown> }) {
  const [token, setToken] = useState("");
  const [busy, setBusy] = useState(false);
  return (
    <form
      onSubmit={(event) => {
        event.preventDefault();
        setBusy(true);
        run(invoke("publish_connect", { token }).then(onDone).finally(() => setBusy(false)));
      }}
    >
      <p>
        PR을 올리려면 쓰기 권한이 있는 토큰이 따로 필요합니다.{" "}
        <button type="button" onClick={() => run(openLink(publishTokenUrl("Deskweave PR")))}>
          토큰 만들기
        </button>
        를 누르고, Repository access에서 {repo}처럼 올릴 저장소만 고릅니다. 토큰은 이 Mac의 키체인에만 저장하고 에이전트에게 주지 않습니다.
      </p>
      <div>
        <input
          type="password"
          aria-label="쓰기 권한이 있는 GitHub 토큰"
          placeholder="github_pat_…"
          autoComplete="off"
          value={token}
          onChange={(event) => setToken(event.target.value)}
        />
        <button disabled={busy || token.trim() === ""}>{busy ? "확인 중…" : "연결"}</button>
      </div>
    </form>
  );
}
