import { invoke } from "@tauri-apps/api/core";
import { type ReactNode, useCallback, useState } from "react";
import type { DeviceView } from "../device/model.ts";
import { Screen } from "../device/Screen.tsx";
import { definePane, type PaneProps } from "../pane.ts";
import { usePolling } from "../polling.ts";
import "../device/device.css";

const REFRESH_MS = 1000;

const BUTTONS = [
  ["GoBack", "뒤로"],
  ["GoHome", "홈"],
  ["AppSwitch", "최근 앱"],
];

function DevicePane({ space, visible, notify }: PaneProps) {
  const here = space.id === "personal";
  const [view, setView] = useState<DeviceView>();
  // A new key asks for the view at once.
  const [asked, setAsked] = useState(0);

  usePolling(
    visible && here,
    String(asked),
    async (isCurrent) => {
      try {
        const view = await invoke<DeviceView>("device_view");
        if (isCurrent()) setView(view);
      } catch (error) {
        notify(String(error));
      }
    },
    REFRESH_MS,
  );

  const run = useCallback(
    async (command: string, args?: Record<string, unknown>) => {
      try {
        await invoke(command, args);
        notify("");
      } catch (error) {
        notify(String(error));
      }
      setAsked((count) => count + 1);
    },
    [notify],
  );

  if (!here) return <div className="device device-note">가상 기기는 이 창에서 쓸 수 없습니다. 다른 창에서 쓰세요.</div>;
  if (!view) return <div className="device" />;

  const note = (text: string, button?: ReactNode) => (
    <div className="device device-note">
      {view.problem && <p className="error">{view.problem}</p>}
      <p>{text}</p>
      {button}
    </div>
  );
  switch (view.state) {
    case "missing":
      return note("deskweave-kakao라는 이름의 Android 가상 기기가 없습니다. 만드는 방법은 docs/guide.md의 카카오톡 연결에 있습니다.");
    case "off":
      return note("가상 기기가 꺼져 있습니다. 켜면 메모리를 4~5GB 씁니다.", <button className="primary" onClick={() => run("device_start")}>켜기</button>);
    case "starting":
      return note("가상 기기를 켜고 있습니다. 처음에는 1분쯤 걸릴 수 있습니다.");
    case "stopping":
      return note("가상 기기를 끄고 있습니다.");
    case "elsewhere":
      return note(
        "가상 기기가 별도 창에서 돌고 있습니다. 가져오면 그 창을 닫고 여기에서 다시 켭니다.",
        <button className="primary" onClick={() => run("device_start")}>여기로 가져오기</button>,
      );
    case "on":
      return (
        <div className="device">
          <header className="bar">
            {BUTTONS.map(([key, label]) => (
              <button key={key} disabled={view.busy} onClick={() => run("device_key", { key })}>
                {label}
              </button>
            ))}
            <span className="bar-title" />
            <button className="quiet muted" disabled={view.busy} onClick={() => run("device_stop")}>
              끄기
            </button>
          </header>
          <Screen size={view.size} visible={visible} busy={view.busy} notify={notify} />
        </div>
      );
  }
}

export default definePane({ title: "가상 기기", component: DevicePane });
