import { useState } from "react";
import { Logo, SettingsIcon } from "./icons.tsx";
import { inputSettings } from "./input-settings.ts";
import { Popover } from "./popover.tsx";
import { chooseTheme, SYSTEM, useThemeChoice } from "./theme.ts";
import { type Theme, THEMES } from "./themes.ts";

interface SettingsMenuProps {
  checking: boolean;
  onCheckAccounts(): void;
  tracing: boolean;
  onTrace(on: boolean): void;
}

export function SettingsMenu({ checking, onCheckAccounts, tracing, onTrace }: SettingsMenuProps) {
  const [hangulFix, setHangulFix] = useState(inputSettings.hangulFix);
  return (
    <Popover label={<SettingsIcon />} title="설정">
      {(close) => (
        <div className="settings">
          <ThemePicker />
          <div className="menu-title">입력</div>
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
          <div className="menu-title">계정</div>
          <button
            disabled={checking}
            onClick={() => {
              close();
              onCheckAccounts();
            }}
          >
            계정 확인
          </button>
        </div>
      )}
    </Popover>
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
      <div className="menu-title">테마 · 두 창에 함께 적용됩니다</div>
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
