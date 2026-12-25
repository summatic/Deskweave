import { type Agent, agentsOf, isHigh, whenText } from "./accounts.ts";
import type { SpaceInfo } from "./pane.ts";
import { Popover } from "./popover.tsx";
import type { Secretary } from "./secretary/model.ts";
import { StateMark } from "./state.tsx";
import type { Accounts } from "./use-accounts.ts";
import "./status-bar.css";

interface StatusBarProps {
  space: SpaceInfo;
  secretary: Secretary;
  /** How many things wait for the user's decision. */
  waiting: number;
  accounts: Accounts;
  onFeedback(): void;
  onOpenSettings(): void;
}

/** Which window this is, what waits, which accounts its agents use and how much of their plans is used up. */
export function StatusBar({ space, secretary, waiting, accounts, onFeedback, onOpenSettings }: StatusBarProps) {
  const { status, error, checking, checkedAt, check } = accounts;
  const warnings = status?.warnings ?? [];
  return (
    <footer className="status-bar">
      <span className="status-space">{space.title} 창</span>
      {waiting > 0 && (
        <button className="quiet state" data-state="feedback" onClick={onFeedback}>
          <StateMark state="feedback" /> 피드백 대기 {waiting}
        </button>
      )}
      {status &&
        agentsOf(status).map((agent) => (
          <AgentStatus key={agent.id} agent={agent} onOpenSettings={onOpenSettings} />
        ))}
      {warnings.length > 0 && (
        <Popover label={<span className="high">계정 설정 주의</span>}>
          {() => warnings.map((warning) => <p key={warning}>{warning}</p>)}
        </Popover>
      )}
      <span className="spacer" />
      {secretary.model && <span>비서 {secretary.model}</span>}
      {error && <span className="high">{error}</span>}
      <button className="quiet" onClick={check} disabled={checking} title="계정과 사용량을 다시 확인합니다">
        {checking ? "확인하는 중…" : checkedAt ? `${whenText(checkedAt)} 확인` : "다시 확인"}
      </button>
    </footer>
  );
}

function AgentStatus({ agent, onOpenSettings }: { agent: Agent; onOpenSettings(): void }) {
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
      {(close) => (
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
            <button
              onClick={() => {
                close();
                onOpenSettings();
              }}
            >
              환경설정에서 연결
            </button>
          )}
        </div>
      )}
    </Popover>
  );
}
