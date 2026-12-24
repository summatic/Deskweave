import { invoke } from "@tauri-apps/api/core";
import { type FormEvent, useState } from "react";

const PAGES = {
  project: "https://console.cloud.google.com/projectcreate",
  api: "https://console.cloud.google.com/apis/library/drive.googleapis.com",
  consent: "https://console.cloud.google.com/auth/overview",
  client: "https://console.cloud.google.com/auth/clients/create",
};

interface ConnectProps {
  spaceTitle: string;
  /** Whether a client was stored before. */
  known: boolean;
  onOpen(url: string): void;
  onConnected(): void;
}

/** Takes the user's own Google client and waits for the browser. */
export function Connect({ spaceTitle, known, onOpen, onConnected }: ConnectProps) {
  const [asking, setAsking] = useState(!known);
  const [client, setClient] = useState("");
  const [secret, setSecret] = useState("");
  const [waiting, setWaiting] = useState(false);
  const [error, setError] = useState("");

  const connect = async (event: FormEvent) => {
    event.preventDefault();
    setWaiting(true);
    setError("");
    try {
      await invoke("drive_connect", asking ? { client, secret } : {});
      onConnected();
    } catch (reason) {
      setError(String(reason));
    }
    setWaiting(false);
  };
  const page = (name: keyof typeof PAGES, text: string) => (
    <button type="button" onClick={() => onOpen(PAGES[name])}>
      {text}
    </button>
  );

  return (
    <form className="drive-connect" onSubmit={connect}>
      <h2>{spaceTitle} Google Drive 연결</h2>
      {asking ? (
        <>
          <p>내 Google 계정에 Deskweave용 연결을 하나 만듭니다. 처음 한 번만 하면 됩니다. 모두 {spaceTitle} 창에서 쓸 계정으로 합니다.</p>
          <ol>
            <li>{page("project", "프로젝트 만들기")}에서 이름을 적고 만듭니다.</li>
            <li>{page("api", "Google Drive API")}에서 방금 만든 프로젝트를 고르고 <strong>사용</strong>을 누릅니다.</li>
            <li>
              {page("consent", "Google 인증 플랫폼")}에서 <strong>시작하기</strong>를 누르고 앱 이름과 이메일을 적습니다. 대상은 회사
              계정이면 <strong>내부</strong>, 아니면 <strong>외부</strong>입니다. 외부면 <strong>대상</strong> 화면에서 내 이메일을 테스트 사용자로 추가합니다.
            </li>
            <li>
              {page("client", "클라이언트 만들기")}에서 유형을 <strong>데스크톱 앱</strong>으로 고르고, 나온 두 값을 붙여 넣습니다. 이 Mac의
              키체인에만 저장합니다.
              <label>
                클라이언트 ID
                <input
                  placeholder="….apps.googleusercontent.com"
                  autoComplete="off"
                  spellCheck={false}
                  value={client}
                  onChange={(event) => setClient(event.target.value)}
                />
              </label>
              <label>
                클라이언트 보안 비밀번호
                <input type="password" autoComplete="off" value={secret} onChange={(event) => setSecret(event.target.value)} />
              </label>
            </li>
          </ol>
          <p className="drive-muted">
            외부로 만든 연결이 테스트 상태로 있으면 Google이 7일마다 다시 로그인하게 합니다. 그때는 버튼 하나만 누르면 됩니다. 회사 계정은 관리자가 막아 두었을 수 있습니다.
          </p>
        </>
      ) : (
        <p>
          Google 로그인이 끝났습니다. 다시 로그인하면 이어서 쓸 수 있습니다.{" "}
          <button type="button" onClick={() => setAsking(true)}>
            다른 클라이언트 ID 넣기
          </button>
        </p>
      )}
      <p className="drive-muted">
        파일을 찾아 읽고 저장할 수 있도록 Drive 전체 권한을 받습니다. 앱은 파일을 지우거나 공유하지 않습니다. 확인되지 않은 앱이라는 경고는 직접 만든 연결이라 나옵니다.
      </p>
      {error && (
        <p className="drive-error" role="alert">
          {error}
        </p>
      )}
      {waiting ? (
        <p role="status">
          브라우저에서 로그인을 마쳐 주세요…{" "}
          <button type="button" onClick={() => void invoke("drive_cancel")}>
            그만두기
          </button>
        </p>
      ) : (
        <button className="primary" disabled={asking && (client.trim() === "" || secret.trim() === "")}>
          Google로 로그인
        </button>
      )}
    </form>
  );
}
