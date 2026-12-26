import { Logo } from "../icons.tsx";
import { LOOKS } from "../looks.ts";
import { chooseLook, chooseTheme, SYSTEM, useLook, useThemeChoice } from "../theme.ts";
import { type Theme, THEMES } from "../themes.ts";
import {
  changeUi,
  CURSOR_STYLES,
  DEFAULTS,
  LINE_HEIGHTS,
  READING_SIZES,
  TERMINAL_SIZES,
  type UiSettings,
  useUiSettings,
} from "../ui-settings.ts";
import { Check, Pick } from "./fields.tsx";

const pixels = (sizes: number[]) => sizes.map((size) => [size, `${size}px`] as const);
const STYLES = Object.entries(CURSOR_STYLES) as [UiSettings["cursorStyle"], string][];

interface DisplaySettingsProps {
  tracing: boolean;
  onTrace(on: boolean): void;
}

export function DisplaySettings({ tracing, onTrace }: DisplaySettingsProps) {
  const ui = useUiSettings();
  return (
    <>
      <section>
        <h3>모양 · 두 창에 함께 적용됩니다</h3>
        <LookPicker />
      </section>
      <section>
        <h3>테마 · 두 창에 함께 적용됩니다</h3>
        <ThemePicker />
      </section>
      <section>
        <h3>글자 · 두 창에 함께 적용됩니다</h3>
        <Pick
          label="대화와 문서 글자 크기"
          value={ui.readingSize}
          options={pixels(READING_SIZES)}
          onChange={(readingSize) => changeUi({ readingSize })}
        />
        <Pick
          label="터미널 글자 크기"
          value={ui.terminalSize}
          options={pixels(TERMINAL_SIZES)}
          onChange={(terminalSize) => changeUi({ terminalSize })}
        />
        <Pick
          label="터미널 줄 간격"
          value={ui.lineHeight}
          options={LINE_HEIGHTS.map((height) => [height, `${height}배`] as const)}
          onChange={(lineHeight) => changeUi({ lineHeight })}
        />
        <label className="settings-line">
          <span>
            터미널 글꼴
            <small>Mac에 설치된 고정폭 글꼴의 이름을 적습니다. 비우거나 없는 이름이면 Menlo를 씁니다.</small>
          </span>
          <input
            placeholder="Menlo"
            spellCheck={false}
            maxLength={60}
            value={ui.terminalFont}
            onChange={(event) => changeUi({ terminalFont: event.target.value })}
          />
        </label>
      </section>
      <section>
        <h3>터미널 · 두 창에 함께 적용됩니다</h3>
        <Pick label="커서 모양" value={ui.cursorStyle} options={STYLES} onChange={(cursorStyle) => changeUi({ cursorStyle })} />
        <Check checked={ui.cursorBlink} onChange={(cursorBlink) => changeUi({ cursorBlink })}>
          커서 깜박이기
        </Check>
        <Check checked={ui.copyOnSelect} onChange={(copyOnSelect) => changeUi({ copyOnSelect })}>
          끌어서 선택하면 바로 복사하기
        </Check>
      </section>
      <section>
        <h3>입력 · 두 창에 함께 적용됩니다</h3>
        <Check
          checked={ui.enterSends}
          onChange={(enterSends) => changeUi({ enterSends })}
          hint="끄면 Enter는 줄을 바꾸고 ⌘Enter로 보냅니다."
        >
          비서에게 Enter로 보내기
        </Check>
        <Check checked={ui.hangulFix} onChange={(hangulFix) => changeUi({ hangulFix })}>
          터미널 한글 보정
        </Check>
        <Check checked={tracing} onChange={onTrace} hint="이 창에서 입력한 글자를 그대로 기록합니다. 앱을 끄면 꺼집니다.">
          입력 기록
        </Check>
      </section>
      <button className="settings-reset" onClick={() => changeUi(DEFAULTS)}>
        글자, 터미널, 입력을 처음 값으로
      </button>
    </>
  );
}

function LookPicker() {
  const { id: chosen } = useLook();
  return (
    <>
      {LOOKS.map(({ id, name, hint }) => (
        <button key={id} className="quiet row" aria-pressed={id === chosen} onClick={() => chooseLook(id)}>
          {name}
          <small className="look-hint">{hint}</small>
        </button>
      ))}
    </>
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
      <button className="quiet row" aria-pressed={choice === SYSTEM} onClick={() => chooseTheme(SYSTEM)}>
        시스템 설정 따라가기
      </button>
      {GROUPS.map(([type, title]) => (
        <div key={type} className="themes" role="group" aria-label={title}>
          {THEMES.filter((theme) => theme.type === type).map((theme) => (
            <button key={theme.id} className="quiet row" aria-pressed={choice === theme.id} onClick={() => chooseTheme(theme.id)}>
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
