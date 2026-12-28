import "./fake.ts";
import type { CSSProperties, ReactNode } from "react";
import { createRoot } from "react-dom/client";
import tokens from "../../src/design/tokens.css?raw";
import { Avatar } from "../../src/avatar.tsx";
import * as icons from "../../src/icons.tsx";
import { MoreMenu } from "../../src/popover.tsx";
import { Prose } from "../../src/prose.tsx";
import { StateMark, StateName } from "../../src/state.tsx";
import { STATES } from "../../src/states.ts";
import { startTheme } from "../../src/theme.ts";
import { THEMES } from "../../src/themes.ts";
import { startUiSettings } from "../../src/ui-settings.ts";

/** Reads the names from the file itself, so that a new measure shows up here at once. */
const named = (start: string) => [...tokens.matchAll(/^ {2}--([\w-]+):/gm)].map(([, name]) => name).filter((name) => name.startsWith(start));
const COLORS = [...Object.keys(THEMES[0].colors), "accent", "state-running", "state-feedback", "state-done", "added-bg", "removed-bg"];
const { Logo, ...lineIcons } = icons;

function Part({ title, children }: { title: string; children: ReactNode }) {
  return (
    <section>
      <h2>{title}</h2>
      {children}
    </section>
  );
}

function Parts() {
  const theme = new URLSearchParams(location.search).get("theme");
  return (
    <main className="parts">
      <h1>{THEMES.find(({ id }) => id === theme)?.name ?? "시스템 설정에 따른 테마"}</h1>
      <Part title="색 · var(--이름)">
        {COLORS.map((name) => (
          <span key={name} className="color" style={{ "--color": `var(--${name})` } as CSSProperties}>
            {name}
          </span>
        ))}
      </Part>
      <Part title="글자 · var(--font-…)">
        {named("font-").map((name) => (
          <p key={name} style={{ fontSize: `var(--${name})` }}>
            {name} · 한 책상에 엮는 작업 공간 Aa 123
          </p>
        ))}
        <p className="muted">.muted · 덧붙이는 설명</p>
        <p className="error">.error · 저장하지 못했습니다.</p>
      </Part>
      <Part title="간격 · var(--space-…)">
        {named("space-").map((name) => (
          <span key={name} className="room" style={{ "--room": `var(--${name})` } as CSSProperties}>
            {name.slice("space-".length)}
          </span>
        ))}
      </Part>
      <Part title="모서리 · var(--radius-…)">
        {named("radius-").map((name) => (
          <span key={name} className="corner" style={{ borderRadius: `var(--${name})` }}>
            {name.slice("radius-".length)}
          </span>
        ))}
      </Part>
      <Part title="버튼">
        <button className="primary">.primary</button>
        <button>기본</button>
        <button className="quiet">.quiet</button>
        <button aria-label="닫기" className="quiet">
          <icons.CloseIcon />
        </button>
        <button className="primary" disabled>
          .primary 꺼짐
        </button>
        <button disabled>꺼짐</button>
      </Part>
      <Part title="입력">
        <input placeholder="작업 찾기" />
        <select>
          <option>모든 상태</option>
        </select>
        <textarea rows={2} placeholder="고칠 점이나 덧붙일 말" />
        <label>
          <input type="checkbox" defaultChecked /> 켜고 끄기
        </label>
      </Part>
      <Part title="상태">
        {STATES.map((state) => (
          <span key={state} className="part-state">
            <StateName state={state} />
            <StateMark state={state} />
          </span>
        ))}
        <span className="count">3</span>
        <span className="unread" />
      </Part>
      <Part title="목록의 줄 · .quiet.row">
        <button className="quiet row" aria-current>
          고른 줄
        </button>
        <button className="quiet row">다른 줄</button>
      </Part>
      <Part title="막대와 보기 전환 · .bar, .segments, .tag">
        <div className="bar">
          <h2 className="bar-title">
            막대 <span className="tag">초안</span>
          </h2>
          <div className="segments">
            <button aria-pressed>
              편집 <small>2</small>
            </button>
            <button aria-pressed={false}>실행</button>
          </div>
          <button className="primary">할 일</button>
          <MoreMenu title="더 보기">
            <button>연결 끊기</button>
          </MoreMenu>
        </div>
      </Part>
      <Part title="버튼이 있는 줄 · .lines">
        <ul className="lines">
          <li>
            <span className="line-text">
              <strong>아침 정리</strong>
              <small>평일 09:00</small>
            </span>
            <button>수정</button>
          </li>
        </ul>
      </Part>
      <Part title="카드와 알림 · .card, .note, .code">
        <div className="card" data-state="feedback">
          <strong>답을 기다리는 카드</strong>
          <span>색인을 언제 새로 만들까요?</span>
        </div>
        <div className="card">카드</div>
        <div className="note">목록이나 창 전체에 대해 알릴 것</div>
        <pre className="code">npm test</pre>
        <span>
          글 속의 <code>코드</code>
        </span>
      </Part>
      <Part title="진행 · .progress">
        <div className="progress">
          <span data-state="done" />
          <span data-state="running" />
          <span data-state="waiting" />
        </div>
      </Part>
      <Part title="접는 묶음 · .fold">
        <details className="fold">
          <summary>
            스킬 <small>없음</small>
          </summary>
        </details>
        <details className="fold" open>
          <summary>가드레일</summary>
          <p className="muted">지시문과 달리 봇이 어길 수 없습니다.</p>
        </details>
      </Part>
      <Part title="말풍선 · Avatar, .bubble, .day">
        <Avatar name="다라" />
        <div className="bubble">다른 사람이 쓴 글</div>
        <div className="bubble" data-mine>
          내가 쓴 글
        </div>
        <div className="day">12월 25일 금요일</div>
      </Part>
      <Part title="대화의 글 · Prose">
        <Prose text={"**굵게**, `코드`, [링크](https://example.com)\n\n> 인용\n\n- 목록"} />
      </Part>
      <Part title="메뉴 · .menu">
        <div className="menu">
          <span className="menu-title">.menu-title</span>
          <button>이름 바꾸기</button>
          <button>삭제</button>
        </div>
      </Part>
      <Part title="아이콘 · src/icons.tsx">
        <Logo personal="var(--personal)" work="var(--work)" />
        {Object.entries(lineIcons).map(([name, Icon]) => (
          <span key={name} title={name}>
            <Icon />
          </span>
        ))}
      </Part>
    </main>
  );
}

startTheme();
startUiSettings();
createRoot(document.getElementById("app")!).render(<Parts />);
