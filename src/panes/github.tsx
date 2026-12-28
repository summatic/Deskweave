import { invoke } from "@tauri-apps/api/core";
import { type FormEvent, type ReactNode, useCallback, useEffect, useRef, useState } from "react";
import { BranchIcon, IssueIcon, RefreshIcon } from "../icons.tsx";
import { elapsed } from "../inbox/items.ts";
import { definePane, type PaneProps } from "../pane.ts";
import { MoreMenu } from "../popover.tsx";
import "./github.css";

interface Item {
  title: string;
  url: string;
  repo: string;
  number: number;
  draft: boolean;
  /** Empty for an account that no longer exists. */
  author: string;
  labels: string[];
  comments: number;
  updatedAt: string;
}

interface Section {
  total: number;
  incomplete: boolean;
  items: Item[];
}

type Ready = { state: "ready"; login: string } & Record<View, Section>;
type Inbox = { state: "signedOut" } | { state: "expired" } | Ready;

type View = "reviewRequests" | "myPulls" | "assignedIssues";

/** In the order of what is most urgent. */
const VIEWS: readonly { view: View; name: string; empty: string }[] = [
  { view: "reviewRequests", name: "리뷰할 PR", empty: "내 리뷰를 기다리는 PR이 없습니다." },
  { view: "myPulls", name: "내 PR", empty: "내가 연 PR이 없습니다." },
  { view: "assignedIssues", name: "내 이슈", empty: "나에게 할당된 이슈가 없습니다." },
];

interface Params {
  view: View;
}

const REFRESH_MS = 5 * 60 * 1000;

/** Fills in GitHub's form for a token that can only read pull requests and issues. */
function newTokenUrl(spaceTitle: string): string {
  const query = new URLSearchParams({
    name: `Deskweave ${spaceTitle}`,
    expires_in: "90",
    pull_requests: "read",
    issues: "read",
  });
  return `https://github.com/settings/personal-access-tokens/new?${query}`;
}

function GitHubPane({ space, visible, params, setParams, setTitle }: PaneProps<Params>) {
  const [inbox, setInbox] = useState<Inbox>();
  const [error, setError] = useState("");
  const [busy, setBusy] = useState(false);
  const latest = useRef(0);

  /** Runs an optional change first, then reads the inbox. Only the newest call may show its result. */
  const load = useCallback(async (change?: () => Promise<unknown>) => {
    const call = ++latest.current;
    setBusy(true);
    try {
      await change?.();
      const next = await invoke<Inbox>("github_inbox");
      if (call !== latest.current) return;
      setInbox(next);
      setError("");
    } catch (reason) {
      if (call === latest.current) setError(String(reason));
    } finally {
      if (call === latest.current) setBusy(false);
    }
  }, []);

  useEffect(() => {
    if (!visible) return;
    void load();
    const timer = setInterval(() => void load(), REFRESH_MS);
    return () => clearInterval(timer);
  }, [visible, load]);

  const reviews = inbox?.state === "ready" ? inbox.reviewRequests.total : 0;
  useEffect(() => {
    setTitle(reviews > 0 ? `GitHub (${reviews})` : "GitHub");
  }, [reviews, setTitle]);

  const openLink = (url: string) => {
    invoke("open_link", { url }).catch((reason) => setError(String(reason)));
  };

  const problem = error && (
    <p className="error github-problem" role="alert">
      {error}
    </p>
  );
  if (inbox?.state === "ready") {
    return (
      <Lists
        inbox={inbox}
        busy={busy}
        problem={problem}
        view={params.view}
        onView={(view) => setParams({ view })}
        onOpen={openLink}
        onRefresh={() => void load()}
        onDisconnect={() => void load(() => invoke("github_disconnect"))}
      />
    );
  }
  return (
    <div className="page">
      <div className="page-body">
        {problem}
        {!inbox && busy && <p className="muted">불러오는 중…</p>}
        {!inbox && !busy && <button onClick={() => void load()}>다시 시도</button>}
        {inbox && (
          <Connect
            spaceTitle={space.title}
            expired={inbox.state === "expired"}
            busy={busy}
            onOpen={openLink}
            onConnect={(token) => void load(() => invoke("github_connect", { token }))}
          />
        )}
      </div>
    </div>
  );
}

interface ListsProps {
  inbox: Ready;
  busy: boolean;
  problem: ReactNode;
  /** The first list with something in it, unless the user chose one. */
  view?: View;
  onView(view: View): void;
  onOpen(url: string): void;
  onRefresh(): void;
  onDisconnect(): void;
}

function Lists({ inbox, busy, problem, view, onView, onOpen, onRefresh, onDisconnect }: ListsProps) {
  const [words, setWords] = useState("");
  const shown = VIEWS.find((other) => other.view === view) ?? VIEWS.find((other) => inbox[other.view].total > 0) ?? VIEWS[0];
  const section = inbox[shown.view];
  const wanted = words.trim().toLowerCase();
  const items = section.items.filter(({ title, repo, number, author, labels }) =>
    [title, `${repo} #${number}`, author, ...labels].join("\n").toLowerCase().includes(wanted),
  );
  const hidden = section.total - section.items.length;
  return (
    <div className="page">
      <header className="bar">
        <div className="segments" role="group" aria-label="보기">
          {VIEWS.map(({ view, name }) => (
            <button key={view} aria-pressed={view === shown.view} onClick={() => onView(view)}>
              {name}
              <small>{inbox[view].total}</small>
            </button>
          ))}
        </div>
        <input
          type="search"
          aria-label="목록에서 찾기"
          placeholder="제목, 저장소, 라벨"
          value={words}
          onChange={(event) => setWords(event.target.value)}
        />
        <button className="quiet" aria-label="새로 고침" title={busy ? "불러오는 중…" : "새로 고침"} disabled={busy} onClick={onRefresh}>
          <RefreshIcon />
        </button>
        <MoreMenu title="GitHub 메뉴">
          <span className="menu-title">{inbox.login}</span>
          <button onClick={() => onOpen("https://github.com/notifications")}>GitHub 알림 열기</button>
          <button onClick={onDisconnect}>연결 끊기</button>
        </MoreMenu>
      </header>
      {problem}
      <div className="github-list">
        {section.items.length === 0 && <p className="empty">{shown.empty}</p>}
        {section.items.length > 0 && items.length === 0 && <p className="empty">찾는 것이 이 목록에 없습니다.</p>}
        <ul>
          {items.map((item) => (
            <li key={item.url}>
              <Row item={item} issue={shown.view === "assignedIssues"} mine={item.author === inbox.login} onOpen={onOpen} />
            </li>
          ))}
        </ul>
        {hidden > 0 && <p className="muted">최근에 바뀐 {section.items.length}개만 보입니다. 이 밖에 {hidden}개가 더 있습니다.</p>}
        {section.incomplete && <p className="muted">GitHub 검색이 중간에 끝나 일부가 빠졌을 수 있습니다.</p>}
      </div>
    </div>
  );
}

const day = new Intl.DateTimeFormat("ko-KR", { dateStyle: "medium", timeStyle: "short" });

function Row({ item, issue, mine, onOpen }: { item: Item; issue: boolean; mine: boolean; onOpen(url: string): void }) {
  const { title, url, repo, number, draft, author, labels, comments, updatedAt } = item;
  const updated = Date.parse(updatedAt);
  const about = [`${repo} #${number}`, !mine && author, comments > 0 && `댓글 ${comments}개`].filter(Boolean).join(" · ");
  return (
    <button className="quiet row github-row" title={title} onClick={() => onOpen(url)}>
      {issue ? <IssueIcon /> : <BranchIcon />}
      <span className="github-title">
        <span>{title}</span>
        {draft && <span className="tag">초안</span>}
        {labels.map((label) => (
          <span key={label} className="tag">
            {label}
          </span>
        ))}
      </span>
      <time dateTime={updatedAt} title={`${day.format(updated)}에 바뀜`}>
        {elapsed(updated, Date.now())}
      </time>
      <small>{about}</small>
    </button>
  );
}

interface ConnectProps {
  spaceTitle: string;
  expired: boolean;
  busy: boolean;
  onOpen(url: string): void;
  onConnect(token: string): void;
}

function Connect({ spaceTitle, expired, busy, onOpen, onConnect }: ConnectProps) {
  const [token, setToken] = useState("");
  const submit = (event: FormEvent) => {
    event.preventDefault();
    onConnect(token);
  };
  return (
    <form className="github-connect" onSubmit={submit}>
      <h2>{spaceTitle} GitHub 연결</h2>
      {expired && <p>저장된 토큰이 만료됐거나 취소됐습니다. 새 토큰을 넣어 주세요.</p>}
      <ol>
        <li>
          브라우저에서 {spaceTitle} 계정으로 GitHub에 로그인한 뒤{" "}
          <button type="button" onClick={() => onOpen(newTokenUrl(spaceTitle))}>
            토큰 만들기
          </button>
          를 누릅니다. PR과 이슈 읽기 권한만 미리 골라져 있습니다.
        </li>
        <li>
          조직의 저장소를 보려면 Resource owner를 그 조직으로 바꿉니다. Repository access는 All
          repositories로 고릅니다.
        </li>
        <li>만든 토큰을 여기에 붙여 넣습니다. 이 Mac의 키체인에만 저장합니다.</li>
      </ol>
      <div className="github-token">
        <input
          type="password"
          aria-label="GitHub 토큰"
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

export default definePane<Params>({ title: "GitHub", component: GitHubPane });
