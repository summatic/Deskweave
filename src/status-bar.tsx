import { invoke } from "@tauri-apps/api/core";
import { useCallback, useEffect, useRef, useState } from "react";
import { type AccountStatus, type Agent, agentsOf, isHigh, whenText } from "./accounts.ts";
import { Popover } from "./popover.tsx";
import "./status-bar.css";

/** The numbers come from the services, which refuse apps that ask too often. */
const REFRESH_MS = 5 * 60_000;
/** Coming back to the window, for example from signing in with the browser, asks sooner. */
const RETURN_MS = 60_000;

/** Which accounts this window's agents use, and how much of their plans is used up. */
export function StatusBar() {
  const [status, setStatus] = useState<AccountStatus>();
  const [error, setError] = useState("");
  const [checking, setChecking] = useState(false);
  const [checkedAt, setCheckedAt] = useState<Date>();
  const last = useRef({ running: false, at: 0 });

  const check = useCallback(async () => {
    if (last.current.running) return;
    last.current = { running: true, at: Date.now() };
    setChecking(true);
    try {
      setStatus(await invoke<AccountStatus>("account_status"));
      setCheckedAt(new Date());
      setError("");
    } catch (error) {
      setError(String(error));
    }
    last.current.running = false;
    setChecking(false);
  }, []);

  useEffect(() => {
    const checkAfter = (age: number) => {
      if (!document.hidden && Date.now() - last.current.at >= age) check();
    };
    check();
    const timer = setInterval(() => checkAfter(REFRESH_MS), REFRESH_MS / 5);
    const onReturn = () => checkAfter(RETURN_MS);
    window.addEventListener("focus", onReturn);
    document.addEventListener("visibilitychange", onReturn);
    return () => {
      clearInterval(timer);
      window.removeEventListener("focus", onReturn);
      document.removeEventListener("visibilitychange", onReturn);
    };
  }, [check]);

  const warnings = status?.warnings ?? [];
  return (
    <footer className="status-bar">
      {status && agentsOf(status).map((agent) => <AgentStatus key={agent.name} agent={agent} />)}
      {warnings.length > 0 && (
        <Popover label={<span className="high">계정 설정 주의</span>}>
          {() => warnings.map((warning) => <p key={warning}>{warning}</p>)}
        </Popover>
      )}
      <span className="spacer" />
      {error && <span className="high">{error}</span>}
      <button onClick={check} disabled={checking} title="계정과 사용량을 다시 확인합니다">
        {checking ? "확인하는 중…" : checkedAt ? `${whenText(checkedAt)} 확인` : "다시 확인"}
      </button>
    </footer>
  );
}

function AgentStatus({ agent }: { agent: Agent }) {
  const { name, signedIn, account, organization, plan, limits, problem } = agent;
  const label = (
    <>
      <strong>{name}</strong>
      {signedIn ? (
        <>
          <span className="account">{account}</span>
          {plan && <span>{plan}</span>}
          {limits
            .filter((limit) => limit.main || isHigh(limit))
            .map((limit) => (
              <span key={limit.label} className={isHigh(limit) ? "high" : "use"}>
                {limit.label} {Math.round(limit.used)}%
              </span>
            ))}
          {problem && <span>사용량 모름</span>}
        </>
      ) : (
        <span>{problem ? "확인 못 함" : "로그인 안 됨"}</span>
      )}
    </>
  );
  return (
    <Popover label={label}>
      {() => (
        <div className="agent-details">
          <div>{account ?? (problem ? "계정을 알 수 없습니다." : "로그인하지 않았습니다.")}</div>
          {(organization || plan) && (
            <div className="muted">{[organization, plan].filter(Boolean).join(" · ")}</div>
          )}
          {limits.length > 0 && (
            <table>
              <tbody>
                {limits.map((limit) => (
                  <tr key={limit.label}>
                    <th scope="row">{limit.label}</th>
                    <td className={isHigh(limit) ? "high" : undefined}>{Math.round(limit.used)}% 사용</td>
                    <td className="muted">{limit.resetsAt && `${whenText(limit.resetsAt)}에 초기화`}</td>
                  </tr>
                ))}
              </tbody>
            </table>
          )}
          {problem && <p>{problem}</p>}
          {!signedIn && !problem && (
            <p className="muted">
              터미널에서 <code>{name === "Codex" ? "codex login" : "claude"}</code>을 실행해 로그인합니다.
            </p>
          )}
        </div>
      )}
    </Popover>
  );
}
