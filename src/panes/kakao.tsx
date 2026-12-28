import { invoke } from "@tauri-apps/api/core";
import { Fragment, useCallback, useState } from "react";
import { Avatar } from "../avatar.tsx";
import { clockOf, dayOf, follows } from "../days.ts";
import { choices, type KakaoView, type Line, talks } from "../kakao/model.ts";
import { definePane, type PaneProps } from "../pane.ts";
import { usePolling } from "../polling.ts";
import { MoreMenu } from "../popover.tsx";
import { useChat } from "../secretary/store.ts";
import "../slack/slack.css";

const REFRESH_MS = 5000;

function KakaoPane({ space, visible, open, notify }: PaneProps) {
  const here = space.id === "personal";
  const [view, setView] = useState<KakaoView>();
  const [chosen, setChosen] = useState("");
  const { sends } = useChat();
  const [choosing, setChoosing] = useState(false);
  const [forgetting, setForgetting] = useState(false);
  const [busy, setBusy] = useState(false);

  usePolling(
    visible && here && !busy,
    "",
    async (isCurrent) => {
      try {
        const view = await invoke<KakaoView>("kakao_view");
        if (isCurrent()) setView(view);
      } catch (error) {
        notify(String(error));
      }
    },
    REFRESH_MS,
  );

  /** Runs a command. Most return the changed view. */
  const run = useCallback(
    async (command: string, args?: Record<string, unknown>) => {
      setBusy(true);
      try {
        const view = await invoke<KakaoView | null>(command, args);
        if (view) setView(view);
        notify("");
      } catch (error) {
        notify(String(error));
      }
      setBusy(false);
    },
    [notify],
  );

  if (!here) return <div className="slack slack-center">카카오톡은 이 창에서 쓸 수 없습니다. 다른 창에서 쓰세요.</div>;
  if (!view) return <div className="slack" />;
  if (!view.enabled) {
    return (
      <div className="slack slack-connect">
        <h2>카카오톡 연결</h2>
        <p>앱 안의 Android 가상 기기에서 카카오톡 화면을 읽고, 승인한 글만 보냅니다. 켜 두면 앱과 함께 가상 기기도 켜지고 꺼지며, 메모리를 4~5GB 씁니다. 준비 방법은 docs/guide.md에 있습니다.</p>
        <ul>
          <li>카카오톡 알림으로 온 글은 고르지 않은 방의 글도 이 Mac의 개인 창 기록에 저장합니다. 비서에게는 고른 방만 보여 줍니다.</li>
          <li>고른 방의 글은 비서에게 카카오톡 이야기를 할 때 AI 회사(Claude나 Codex)로 전달됩니다. 다른 사람이 쓴 글도 포함됩니다.</li>
          <li>카카오가 제공하는 방식이 아니라서 계정 이용이 제한될 수 있습니다.</li>
        </ul>
        <button disabled={busy} onClick={() => run("kakao_enable", { enabled: true })}>
          켜기
        </button>
      </div>
    );
  }
  const rooms = talks(view, sends);
  const room = rooms.find(({ name }) => name === chosen) ?? rooms[0];
  const choosingNow = choosing || view.rooms.length === 0;
  return (
    <div className="slack-window">
      {rooms.length > 0 && (
        <nav>
          {rooms.map(({ name, last, time, unread }) => (
            <button key={name} className="quiet row kakao-room" aria-current={name === room?.name} title={name} aria-label={unread ? `${name}, 안 읽은 글 ${unread}개` : name} onClick={() => setChosen(name)}>
              <Avatar name={name} />
              <span>{name}</span>
              <time>{time}</time>
              <small>{last}</small>
              {unread && <span className="count">{unread}</span>}
            </button>
          ))}
        </nav>
      )}
      <div className="slack">
        <header className="bar">
          <h2 className="bar-title">{room?.name ?? "카카오톡"}</h2>
          {view.rooms.length > 0 && (
            <button className="quiet" onClick={() => setChoosing(!choosing)}>
              {choosing ? "대화로 돌아가기" : "방 고르기"}
            </button>
          )}
          <MoreMenu title="카카오톡 메뉴">
            <button
              disabled={busy}
              onClick={() => {
                open("device");
                void run("kakao_open");
              }}
            >
              가상 기기에서 열기
            </button>
            <button disabled={busy} onClick={() => run("kakao_enable", { enabled: false })}>
              카카오톡 끄기
            </button>
          </MoreMenu>
        </header>
        {view.problem && <p className="error">{view.problem}</p>}
        {view.room_open && !view.problem && (
          <p className="error">가상 기기에 대화방이 열려 있습니다. 그 방에 오는 글은 바로 읽음으로 표시되니 닫아 두세요.</p>
        )}
        {choosingNow && (
          <section className="slack-manage">
            <label>
              <input
                type="checkbox"
                checked={view.all !== null}
                disabled={busy}
                onChange={() => run("kakao_set_all", { all: view.all === null })}
              />
              <strong>모든 방 보기</strong>
            </label>
            {view.all && (
              <p>
                채팅 목록에 보이는 방을 모두 비서에게 보여 줍니다. 새 글이 온 방도 저절로 더해집니다. 방 이름은 비서와 말할 때마다, 글은 카카오톡 이야기를 할
                때 AI 회사로 전달됩니다. 뺄 방은 아래에서 체크를 푸세요.
              </p>
            )}
            <p hidden={view.all !== null}>비서에게 보여 줄 방만 고릅니다. 채팅 목록 위쪽에 보이는 방만 나오므로, 쓸 방은 카카오톡에서 고정해 두세요.</p>
            {choices(view).map(({ name, picked, twice }) => (
              <label key={name}>
                <input
                  type="checkbox"
                  checked={picked}
                  disabled={busy || (twice && !picked)}
                  onChange={() => run("kakao_set_room", { room: name, picked: !picked })}
                />
                {name}
                {twice && " (이름이 같은 방이 있어 쓸 수 없습니다)"}
              </label>
            ))}
            <footer>
              <span>
                {forgetting
                  ? "모든 방의 저장한 글을 지웁니다. 되돌릴 수 없습니다. 카카오톡의 글은 그대로이고, 지금 목록에 보이는 마지막 글은 다시 저장됩니다."
                  : "읽은 글은 이 창의 기록에 저장됩니다. 뺀 방의 글도 남지만 비서에게는 보이지 않습니다."}
              </span>
              {forgetting && <button onClick={() => setForgetting(false)}>취소</button>}
              <button
                disabled={busy}
                onClick={() => {
                  if (forgetting) void run("kakao_forget");
                  setForgetting(!forgetting);
                }}
              >
                {forgetting ? "모두 지우기" : "저장한 글 지우기"}
              </button>
            </footer>
          </section>
        )}
        {room && !choosingNow && (
          // A room of its own, so that another one starts at its newest message.
          <div key={room.name} className="slack-scroll">
            <div>
              <Lines lines={room.lines} />
              {room.lines.length === 0 && <p className="empty">아직 읽은 글이 없습니다.</p>}
            </div>
          </div>
        )}
        {room && !choosingNow && (
          <footer className="kakao-more">
            <button disabled={busy} onClick={() => run("kakao_read", { room: room.name })}>
              방을 열어 읽기
            </button>
            <span>알림과 채팅 목록에 나온 글만 보입니다. 방을 열면 빠진 글도 읽고, 상대에게 읽음으로 표시됩니다.</span>
          </footer>
        )}
      </div>
    </div>
  );
}

/** As in KakaoTalk: bubbles, with the user's own at the right. */
function Lines({ lines }: { lines: Line[] }) {
  const said = lines.map(({ by, mine, at }) => ({ by: mine ? "mine" : `by ${by ?? ""}`, at }));
  return lines.map(({ by, mine, text, time, at }, index) => {
    const { newDay, goesOn } = follows(said[index - 1], said[index]);
    const named = !mine && !goesOn;
    return (
      <Fragment key={index}>
        {newDay && <div className="day">{dayOf(at)}에 읽음</div>}
        <article className="kakao-line" data-mine={mine || undefined}>
          {named && by && <Avatar name={by} />}
          {named && <header>{by ?? "보낸 사람 모름"}</header>}
          <div className="bubble" data-mine={mine || undefined}>
            {text}
          </div>
          <time>{time || clockOf(at)}</time>
        </article>
      </Fragment>
    );
  });
}

export default definePane({ title: "카카오톡", component: KakaoPane });
