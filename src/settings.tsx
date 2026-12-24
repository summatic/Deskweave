import { invoke } from "@tauri-apps/api/core";
import { type FormEvent, useEffect, useRef, useState } from "react";
import { AccountSettings } from "./account-settings.tsx";
import { Logo } from "./icons.tsx";
import { inputSettings } from "./input-settings.ts";
import { AssistantSettings } from "./secretary/AssistantSettings.tsx";
import type { SpaceInfo } from "./pane.ts";
import { chooseTheme, SYSTEM, useThemeChoice } from "./theme.ts";
import { type Theme, THEMES } from "./themes.ts";
import type { Accounts } from "./use-accounts.ts";
import "./settings.css";

interface SettingsProps {
  space: SpaceInfo;
  accounts: Accounts;
  onRename(title: string): void;
  tracing: boolean;
  onTrace(on: boolean): void;
  onClose(): void;
}

/** Stays open while the user signs in with the browser, so only its own controls close it. */
export function Settings({ space, accounts, onRename, tracing, onTrace, onClose }: SettingsProps) {
  const dialog = useRef<HTMLDialogElement>(null);
  const [hangulFix, setHangulFix] = useState(inputSettings.hangulFix);
  useEffect(() => dialog.current!.showModal(), []);

  return (
    <dialog ref={dialog} className="settings" aria-label="환경설정" onClose={onClose}>
      <header>
        <h2>환경설정</h2>
        <button aria-label="환경설정 닫기" onClick={() => dialog.current!.close()}>
          ×
        </button>
      </header>
      <AccountSettings space={space} accounts={accounts} />
      <AssistantSettings space={space.id} />
      <WindowName title={space.title} onRename={onRename} />
      <section>
        <h3>테마 · 두 창에 함께 적용됩니다</h3>
        <ThemePicker />
      </section>
      <section>
        <h3>입력</h3>
        <label>
          <input
            type="checkbox"
            checked={hangulFix}
            onChange={(event) => {
              inputSettings.hangulFix = event.target.checked;
              setHangulFix(event.target.checked);
            }}
          />
          한글 보정
        </label>
        <label title="입력한 글자가 그대로 기록됩니다">
          <input type="checkbox" checked={tracing} onChange={(event) => onTrace(event.target.checked)} />
          입력 기록
        </label>
      </section>
    </dialog>
  );
}

/** Only changes what is shown. The folders keep their names. */
function WindowName({ title, onRename }: { title: string; onRename(title: string): void }) {
  const [name, setName] = useState(title);
  const [status, setStatus] = useState("");
  const save = async (event: FormEvent) => {
    event.preventDefault();
    try {
      const saved = await invoke<string>("rename_space", { name });
      setName(saved);
      onRename(saved);
      setStatus("저장했습니다.");
    } catch (error) {
      setStatus(String(error));
    }
  };
  return (
    <section>
      <h3>창 이름 · 이 창에만 적용됩니다</h3>
      <form className="window-name" onSubmit={save}>
        <input
          aria-label="창 이름"
          placeholder="비우면 처음 이름으로 돌아갑니다"
          maxLength={20}
          value={name}
          onChange={(event) => setName(event.target.value)}
        />
        <button>저장</button>
      </form>
      {status && <p role="status">{status}</p>}
    </section>
  );
}

const GROUPS = [
  ["dark", "어두운 테마"],
  ["light", "밝은 테마"],
] as const;

function ThemePicker() {
  const choice = useThemeChoice();
  return (
    <>
      <button aria-pressed={choice === SYSTEM} onClick={() => chooseTheme(SYSTEM)}>
        시스템 설정 따라가기
      </button>
      {GROUPS.map(([type, title]) => (
        <div key={type} className="themes" role="group" aria-label={title}>
          {THEMES.filter((theme) => theme.type === type).map((theme) => (
            <button key={theme.id} aria-pressed={choice === theme.id} onClick={() => chooseTheme(theme.id)}>
              <Swatch theme={theme} />
              {theme.name}
            </button>
          ))}
        </div>
      ))}
    </>
  );
}

function Swatch({ theme: { colors } }: { theme: Theme }) {
  return (
    <span className="swatch" style={{ background: colors.bg, borderColor: colors.line }}>
      <Logo personal={colors.personal} work={colors.work} />
    </span>
  );
}
