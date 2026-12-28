import { invoke } from "@tauri-apps/api/core";
import { type FormEvent, useState } from "react";
import type { BrowserView } from "../browser/model.ts";
import { definePane, type PaneProps } from "../pane.ts";
import { usePolling } from "../polling.ts";
import "../browser/browser.css";

const REFRESH_MS = 1000;

function BrowserPane({ space, visible }: PaneProps) {
  const [view, setView] = useState<BrowserView>();
  const [error, setError] = useState("");
  const [busy, setBusy] = useState(false);
  // A new key asks for the view at once.
  const [asked, setAsked] = useState(0);

  usePolling(
    visible,
    String(asked),
    async (isCurrent) => {
      try {
        const next = await invoke<BrowserView>("browser_view");
        if (isCurrent()) setView(next);
      } catch (reason) {
        if (isCurrent()) setError(String(reason));
      }
    },
    REFRESH_MS,
  );

  const run = async (command: string, args?: Record<string, unknown>) => {
    setBusy(true);
    let failure = "";
    try {
      await invoke(command, args);
    } catch (reason) {
      failure = String(reason);
    }
    setError(failure);
    setBusy(false);
    setAsked((count) => count + 1);
    return !failure;
  };
  const signIn = (address: string) => run("browser_sign_in", { address });

  const problem = error || view?.problem;
  const failure = problem && (
    <p className="error" role="alert">
      {problem}
    </p>
  );
  if (!view) return <div className="page">{failure && <div className="page-body">{failure}</div>}</div>;
  const isOpen = view.window.state !== "closed";
  return (
    <div className="page">
      <header className="bar">
        <h2 className="bar-title">에이전트 브라우저</h2>
        <span className="muted">{view.on ? "켜져 있음" : "꺼져 있음"}</span>
        <button
          className={view.on ? undefined : "primary"}
          disabled={busy || (!view.on && !view.lightpanda)}
          onClick={() => void run("browser_switch", { on: !view.on })}
        >
          {view.on ? "끄기" : "켜기"}
        </button>
      </header>
      <div className="page-body">
        {failure}
        {!view.lightpanda && (
          <p className="note">
            먼저 Mac의 터미널 앱에서 Lightpanda를 설치해 주세요: <code>brew install lightpanda-io/browser/lightpanda</code>
          </p>
        )}
        {view.window.state !== "closed" && <SignInWindow view={view.window} onFinish={() => run("browser_finish")} />}
        {!view.on && (
          <p>
            켜면 {space.title} 창의 에이전트가 웹 페이지를 읽고 검색합니다. 켠 뒤에 새로 시작한 Claude Code와, MCP에서 deskweave-browser를 고른
            봇이 씁니다.
          </p>
        )}
        {view.on && (
          <>
            {view.asked.length > 0 && (
              <section>
                <h2>에이전트가 부탁한 로그인</h2>
                <ul className="lines">
                  {view.asked.map(({ host, url, reason }) => (
                    <li key={host}>
                      <span className="line-text">
                        <strong>{host}</strong>
                        <small>{reason}</small>
                      </span>
                      <button className="primary" disabled={busy || isOpen || !view.chrome} onClick={() => signIn(url)}>
                        로그인하기
                      </button>
                      <button className="quiet muted" disabled={busy} onClick={() => run("browser_dismiss", { host })}>
                        하지 않기
                      </button>
                    </li>
                  ))}
                </ul>
              </section>
            )}
            <section>
              <h2>로그인한 사이트</h2>
              <p className="muted">에이전트가 이 사이트에서 내 계정으로 보고 누를 수 있습니다.</p>
              {!view.chrome && <p className="note">로그인과 캡처에는 Google Chrome이 필요합니다.</p>}
              <ul className="lines">
                {view.sites.map(({ host }) => (
                  <li key={host}>
                    <span className="line-text">{host}</span>
                    <button disabled={busy || isOpen} onClick={() => signIn(host)}>
                      다시 로그인
                    </button>
                    <button className="quiet muted" disabled={busy || isOpen} onClick={() => run("browser_forget", { host })}>
                      지우기
                    </button>
                  </li>
                ))}
              </ul>
              <SignIn disabled={busy || isOpen || !view.chrome} onSend={signIn} />
            </section>
            <details className="fold browser-about">
              <summary>
                저장한 비밀번호로 로그인하기 <small>처음 한 번 설치</small>
              </summary>
              <p>
                이 창의 Chrome에 Apple의 확장 프로그램 ‘iCloud 암호’를 설치합니다. 그 뒤 로그인 칸을 누르면 Mac의 암호 앱에 저장한 비밀번호가
                나옵니다. Mac이 확인 코드를 물을 수 있습니다.
              </p>
              <button disabled={busy || isOpen || !view.chrome} onClick={() => run("browser_extension")}>
                확장 프로그램 설치하기
              </button>
            </details>
            <details className="fold browser-about">
              <summary>
                어떻게 동작하나요 <small>읽기, 캡처, 비밀번호</small>
              </summary>
              <p>
                Lightpanda로 페이지를 읽고 검색합니다. 화면을 봐야 할 때만 Chrome으로 캡처합니다. 켠 뒤에 새로 시작한 Claude Code와, MCP에서
                deskweave-browser를 고른 봇이 씁니다.
              </p>
              <p>
                로그인은 이 창만 쓰는 Chrome에서 하고, 그 사이트의 로그인 상태만 에이전트의 브라우저로 넘깁니다. 비밀번호는 앱과 에이전트가 보지
                않습니다.
              </p>
            </details>
          </>
        )}
      </div>
    </div>
  );
}

function SignInWindow({ view, onFinish }: { view: Exclude<BrowserView["window"], { state: "closed" }>; onFinish(): void }) {
  if (view.state === "reading") return <p role="status">로그인 상태를 넘기는 중입니다…</p>;
  return (
    <div className="note browser-line" role="status">
      <span>
        {view.host ? `Chrome에서 ${view.host}에 로그인한 뒤 눌러 주세요. Chrome 창만 닫으면 로그인이 넘어가지 않습니다.` : "Chrome에서 확장 프로그램을 설치한 뒤 눌러 주세요."}
      </span>
      <button className="primary" onClick={onFinish}>
        마쳤습니다
      </button>
    </div>
  );
}

function SignIn({ disabled, onSend }: { disabled: boolean; onSend(address: string): Promise<boolean> }) {
  const [address, setAddress] = useState("");
  const send = async (event: FormEvent) => {
    event.preventDefault();
    if (await onSend(address.trim())) setAddress("");
  };
  return (
    <form className="browser-form" onSubmit={send}>
      <input
        aria-label="로그인할 사이트"
        placeholder="로그인할 사이트, 예: example.com"
        spellCheck={false}
        value={address}
        onChange={(event) => setAddress(event.target.value)}
      />
      <button disabled={disabled || address.trim() === ""}>로그인 추가</button>
    </form>
  );
}

export default definePane({ title: "브라우저", component: BrowserPane });
