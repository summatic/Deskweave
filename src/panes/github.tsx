import { invoke } from "@tauri-apps/api/core";
import { type FormEvent, useCallback, useEffect, useRef, useState } from "react";
import { definePane, type PaneProps } from "../pane.ts";
import "./github.css";

interface Item {
  title: string;
  url: string;
  repo: string;
  number: number;
  draft: boolean;
  updatedAt: string;
}

interface Section {
  total: number;
  incomplete: boolean;
  items: Item[];
}

type Inbox =
  | { state: "signedOut" }
  | { state: "expired" }
  | {
      state: "ready";
      login: string;
      reviewRequests: Section;
      myPulls: Section;
      assignedIssues: Section;
    };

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

function GitHubPane({ space, visible, setTitle }: PaneProps) {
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

  return (
    <div className="github">
      {error && (
        <p className="github-error" role="alert">
          {error}
        </p>
      )}
      {!inbox && busy && <p className="github-muted">불러오는 중…</p>}
      {inbox?.state === "ready" && (
        <>
          <div className="github-account">
            <strong>{inbox.login}</strong>
            <button disabled={busy} onClick={() => void load()}>
              {busy ? "불러오는 중…" : "새로 고침"}
            </button>
          </div>
          <List title="내 리뷰를 기다리는 PR" section={inbox.reviewRequests} onOpen={openLink} />
          <List title="내가 연 PR" section={inbox.myPulls} onOpen={openLink} />
          <List title="나에게 할당된 이슈" section={inbox.assignedIssues} onOpen={openLink} />
          <footer>
            <button disabled={busy} onClick={() => void load(() => invoke("github_disconnect"))}>
              연결 끊기
            </button>
          </footer>
        </>
      )}
      {(inbox?.state === "signedOut" || inbox?.state === "expired") && (
        <Connect
          spaceTitle={space.title}
          expired={inbox.state === "expired"}
          busy={busy}
          onOpen={openLink}
          onConnect={(token) => void load(() => invoke("github_connect", { token }))}
        />
      )}
    </div>
  );
}

interface ListProps {
  title: string;
  section: Section;
  onOpen(url: string): void;
}

function List({ title, section, onOpen }: ListProps) {
  const hidden = section.total - section.items.length;
  return (
    <section>
      <h2>
        {title} <span className="github-muted">{section.total}</span>
      </h2>
      {section.items.length === 0 && <p className="github-muted">없습니다.</p>}
      <ul>
        {section.items.map((item) => (
          <li key={item.url}>
            <button className="github-item" title={item.title} onClick={() => onOpen(item.url)}>
              <span className="github-title">{item.title}</span>
              <span className="github-muted">
                {item.repo} #{item.number}
                {item.draft && " · 초안"} · {new Date(item.updatedAt).toLocaleDateString("ko-KR")}
              </span>
            </button>
          </li>
        ))}
      </ul>
      {hidden > 0 && <p className="github-muted">이 밖에 {hidden}개가 더 있습니다.</p>}
      {section.incomplete && <p className="github-muted">GitHub 검색이 중간에 끝나 일부가 빠졌을 수 있습니다.</p>}
    </section>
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

export default definePane({ title: "GitHub", area: "side", component: GitHubPane });
