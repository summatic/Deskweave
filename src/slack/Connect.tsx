import { type FormEvent, useState } from "react";
import { CopyManifest } from "./CopyManifest.tsx";
import { APPS_URL, newAppUrl } from "./manifest.ts";

interface ConnectProps {
  open(url: string): void;
  /** `sender` is empty if only reading was wanted. Answers why nothing was connected, or nothing. */
  connect(reader: string, sender: string): Promise<string>;
}

/** The first connection: makes the Slack app from a manifest, and takes its tokens. */
export function Connect({ open, connect }: ConnectProps) {
  const [sending, setSending] = useState(true);
  const [reader, setReader] = useState("");
  const [sender, setSender] = useState("");
  const [error, setError] = useState("");
  const [busy, setBusy] = useState(false);

  async function submit(event: FormEvent) {
    event.preventDefault();
    setBusy(true);
    setError("");
    setError(await connect(reader, sending ? sender : ""));
    setBusy(false);
  }

  return (
    <form className="slack slack-connect" onSubmit={submit}>
      <h2>Slack 연결</h2>
      <p>내 워크스페이스에 Deskweave용 Slack 앱을 하나 만듭니다. 이름과 권한은 manifest에 모두 적혀 있어 직접 고를 것이 없습니다.</p>
      <label>
        <input type="checkbox" checked={sending} onChange={() => setSending(!sending)} />
        봇에게 글 보내기도 준비
      </label>
      <p className="slack-hint">
        {sending
          ? "글은 내 Slack 이름으로 올라갑니다. 비서가 쓴 글은 내가 승인해야 나갑니다."
          : "고른 채널을 읽기만 합니다. 보내기는 나중에 켤 수 있습니다."}
      </p>
      <ol>
        <li>
          <button type="button" onClick={() => open(newAppUrl(sending))}>
            manifest로 Slack 앱 만들기
          </button>
          를 누르면 내용이 채워진 Slack 화면이 열립니다. 워크스페이스를 고르고 <strong>Next(다음)</strong>,{" "}
          <strong>Create(만들기)</strong>를 누릅니다. 전에 만든 앱이 있어도 새로 만듭니다. 권한이 다르면 연결되지 않습니다.
          <details>
            <summary>내용이 채워져 있지 않거나 직접 붙여 넣고 싶다면</summary>
            <p>
              <button type="button" onClick={() => open(APPS_URL)}>
                Slack 앱 목록
              </button>
              에서 <strong>Create New App</strong>을 누르고 manifest로 만들기를 고른 뒤 아래 내용을 붙여 넣습니다.
            </p>
            <CopyManifest sending={sending} />
          </details>
        </li>
        <li>
          만든 앱의 <strong>OAuth & Permissions</strong>에서 <strong>Install to Workspace(설치)</strong>를 누르고 허용합니다. 회사
          워크스페이스는 관리자 승인이 필요할 수 있습니다.
        </li>
        <li>
          같은 화면에 나온 {sending ? "토큰 두 개를" : "토큰을"} 붙여 넣습니다. 토큰은 이 창의 키체인 항목에만 저장됩니다.
          <TokenInput name="Bot User OAuth Token" start="xoxb-" value={reader} onChange={setReader} />
          {sending && <TokenInput name="User OAuth Token" start="xoxp-" value={sender} onChange={setSender} />}
        </li>
      </ol>
      {error && (
        <p className="slack-error" role="alert">
          {error}
        </p>
      )}
      <button disabled={busy || reader.trim() === "" || (sending && sender.trim() === "")}>{busy ? "확인 중…" : "연결"}</button>
    </form>
  );
}

function TokenInput({ name, start, value, onChange }: { name: string; start: string; value: string; onChange(value: string): void }) {
  return (
    <label className="slack-token-field">
      {name}
      <input
        type="password"
        placeholder={`${start}…`}
        autoComplete="off"
        value={value}
        onChange={(event) => onChange(event.target.value)}
      />
    </label>
  );
}
