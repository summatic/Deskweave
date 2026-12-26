import { getVersion } from "@tauri-apps/api/app";
import { invoke } from "@tauri-apps/api/core";
import { type FormEvent, useEffect, useState } from "react";
import type { SpaceInfo } from "../pane.ts";
import { Check, Pick, Problem, useSaved } from "./fields.tsx";

/** Mirrors `General` in src-tauri/src/preferences.rs. */
interface General {
  language: "system" | "ko" | "en";
  awake: "off" | "working" | "scheduled";
}

/** Each in its own words, so that whoever cannot read the page still finds theirs. */
const LANGUAGES = [
  ["system", "시스템 설정 따라가기"],
  ["ko", "한국어"],
  ["en", "English"],
] as const;

const AWAKE = [
  ["off", "막지 않음"],
  ["working", "에이전트가 일하는 동안"],
  ["scheduled", "일하는 동안과 예약이 있는 동안"],
] as const;

const SHORTCUTS = [
  ["환경설정 열기", "⌘,"],
  ["작업면 열고 숨기기", "⌘J"],
];

const REPOSITORY = "https://github.com/summatic/deskweave";

export function GeneralSettings({ space, onRename }: { space: SpaceInfo; onRename(title: string): void }) {
  const { value, change, error } = useSaved(
    () => invoke<General>("general"),
    (general) => invoke("save_general", { general }),
  );
  const [problem, setProblem] = useState("");
  return (
    <>
      <WindowName title={space.title} onRename={onRename} />
      <section>
        <h3>언어 · 두 창에 함께 적용됩니다</h3>
        {value && (
          <Pick
            label="언어 (Language)"
            hint="바꾸면 두 창의 화면을 새로 엽니다. 보내거나 저장하지 않은 글은 사라집니다. 터미널과 작업은 계속됩니다."
            value={value.language}
            options={LANGUAGES}
            onChange={(language) => void invoke("set_language", { language }).catch((reason) => setProblem(String(reason)))}
          />
        )}
        <Problem>{problem}</Problem>
      </section>
      <section>
        <h3>Mac · 두 창에 함께 적용됩니다</h3>
        {value && (
          <Pick
            label="Mac이 저절로 잠들지 않게"
            hint="덮개를 닫으면 막지 못합니다. 배터리로 쓸 때도 막으므로 배터리가 더 빨리 줄어듭니다."
            value={value.awake}
            options={AWAKE}
            onChange={(awake) => void change({ awake })}
          />
        )}
        <Problem>{error}</Problem>
        <LoginItem />
      </section>
      <section>
        <h3>단축키</h3>
        {SHORTCUTS.map(([name, keys]) => (
          <div key={name} className="settings-line">
            <span>{name}</span>
            <kbd>{keys}</kbd>
          </div>
        ))}
      </section>
      <About />
    </>
  );
}

function LoginItem() {
  const [on, setOn] = useState<boolean>();
  const [error, setError] = useState("");
  useEffect(() => {
    invoke<boolean>("login_item").then(setOn, (reason) => setError(String(reason)));
  }, []);
  const change = async (next: boolean) => {
    try {
      await invoke("set_login_item", { on: next });
      setOn(next);
      setError("");
    } catch (reason) {
      setError(String(reason));
    }
  };
  return (
    <>
      <Check
        checked={on ?? false}
        disabled={on === undefined}
        onChange={(next) => void change(next)}
        hint="Mac을 다시 켜도 기다리던 예약 실행이 이어집니다."
      >
        Mac에 로그인할 때 Deskweave 열기
      </Check>
      <Problem>{error}</Problem>
    </>
  );
}

function About() {
  const [version, setVersion] = useState("");
  const [error, setError] = useState("");
  useEffect(() => {
    getVersion().then(setVersion, (reason) => setError(String(reason)));
  }, []);
  const open = (path: string) =>
    invoke("open_link", { url: `${REPOSITORY}${path}` }).catch((reason) => setError(String(reason)));
  return (
    <section>
      <h3>정보</h3>
      <div className="settings-line">
        <span>Deskweave {version}</span>
        <button onClick={() => open("/blob/develop/docs/guide.md")}>사용 설명서</button>
        <button onClick={() => open("/issues")}>문제와 할 일</button>
      </div>
      <Problem>{error}</Problem>
    </section>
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
