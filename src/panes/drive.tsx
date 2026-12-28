import { invoke } from "@tauri-apps/api/core";
import { type FormEvent, type MouseEvent, useCallback, useEffect, useMemo, useRef, useState } from "react";
import "../documents/documents.css";
import { renderMarkdown } from "../documents/markdown.ts";
import { Connect } from "../drive/Connect.tsx";
import "../drive/drive.css";
import { type Draft, type DriveFile, type DriveStatus, isMarkdown, kindOf, limitOf } from "../drive/model.ts";
import { DocumentIcon, FolderIcon } from "../icons.tsx";
import { definePane, type PaneProps } from "../pane.ts";
import { MoreMenu } from "../popover.tsx";

interface DriveParams {
  file: string;
  draft: Draft;
}

interface Opened {
  file: DriveFile;
  text: string | null;
}

interface Folder {
  id: string;
  name: string;
}

const MY_DRIVE: Folder = { id: "root", name: "내 드라이브" };

function DrivePane({ space, visible, params, setParams, open, notify }: PaneProps<DriveParams>) {
  const [status, setStatus] = useState<DriveStatus>();
  const [error, setError] = useState("");
  const look = useCallback(() => {
    invoke<DriveStatus>("drive_status").then(
      (next) => {
        setStatus(next);
        setError("");
      },
      (reason) => setError(String(reason)),
    );
  }, []);
  useEffect(() => {
    if (visible) look();
  }, [visible, look]);
  const openLink = useCallback(
    (url: string) => void invoke("open_link", { url }).catch((reason) => notify(String(reason))),
    [notify],
  );

  if (!status) return <p className={error ? "empty error" : "empty"}>{error || "불러오는 중…"}</p>;
  if (status.account === null) {
    return (
      <div className="drive">
        <Connect key={String(status.known)} spaceTitle={space.title} known={status.known} onOpen={openLink} onConnected={look} />
      </div>
    );
  }
  return (
    <Browser
      account={status.account}
      params={params}
      setParams={setParams}
      onOpen={open}
      onLink={openLink}
      onSignedOut={look}
      notify={notify}
    />
  );
}

interface BrowserProps extends Pick<PaneProps<DriveParams>, "params" | "setParams" | "notify"> {
  account: string;
  onOpen(kind: string, params?: object): void;
  onLink(url: string): void;
  /** Looks again whether the login still works. */
  onSignedOut(): void;
}

function Browser({ account, params, setParams, onOpen, onLink, onSignedOut, notify }: BrowserProps) {
  const { draft } = params;
  const [words, setWords] = useState("");
  /** Empty for the files changed last. */
  const [folders, setFolders] = useState<Folder[]>([]);
  const [listing, setListing] = useState<{ files: DriveFile[]; more: boolean }>();
  const [opened, setOpened] = useState<Opened>();
  const [error, setError] = useState("");
  const [busy, setBusy] = useState(false);
  const newest = useRef(0);

  const failed = useCallback(
    (reason: unknown) => {
      setError(String(reason));
      onSignedOut();
    },
    [onSignedOut],
  );
  /** Only the last answer that was asked for may be shown. */
  const list = useCallback(
    async (words: string, folders: Folder[]) => {
      const call = ++newest.current;
      setListing(undefined);
      try {
        const next = await invoke<{ files: DriveFile[]; more: boolean }>("drive_list", { words, folder: folders.at(-1)?.id });
        if (call !== newest.current) return;
        setListing(next);
        setError("");
      } catch (reason) {
        if (call === newest.current) failed(reason);
      }
    },
    [failed],
  );
  const go = (next: Folder[]) => {
    setWords("");
    setFolders(next);
    void list("", next);
  };
  useEffect(() => void list("", []), [list]);

  useEffect(() => {
    if (!params.file) return;
    let stopped = false;
    setOpened(undefined);
    invoke<Opened>("drive_read", { id: params.file }).then(
      (next) => !stopped && setOpened(next),
      (reason) => !stopped && failed(reason),
    );
    return () => {
      stopped = true;
    };
  }, [params.file, failed]);

  const choose = (file: DriveFile) => {
    if (file.folder) return go([...folders, file]);
    if (draft && draft.id !== file.id) return notify("고치던 글을 저장하거나 되돌린 뒤 다른 파일을 여세요.");
    setParams({ file: file.id });
  };
  const run = async (action: () => Promise<void>) => {
    setBusy(true);
    try {
      await action();
      setError("");
    } catch (reason) {
      failed(reason);
    }
    setBusy(false);
  };
  const save = ({ id, text, seen }: Draft) =>
    run(async () => {
      const file = await invoke<DriveFile>("drive_update", { id, text, seen });
      setOpened({ file, text });
      setParams({ draft: undefined });
    });
  const copy = ({ id }: DriveFile) =>
    run(async () => onOpen("artifacts", { path: await invoke<string>("drive_copy", { id }), raw: false }));

  const search = (event: FormEvent) => {
    event.preventDefault();
    setFolders([]);
    void list(words, []);
  };
  const place = words.trim() && folders.length === 0 ? "찾은 파일" : (folders.at(-1)?.name ?? "최근 바뀐 파일");
  return (
    <div className="documents drive-files">
      <div className="documents-body">
        <nav>
          <form onSubmit={search}>
            <input
              type="search"
              aria-label="Drive에서 찾기"
              placeholder="찾고 Enter"
              value={words}
              onChange={(event) => setWords(event.target.value)}
            />
          </form>
          <div className="drive-places">
            <div className="segments" role="group" aria-label="볼 곳">
              <button aria-pressed={folders.length === 0} onClick={() => go([])}>
                최근
              </button>
              <button aria-pressed={folders.length > 0} onClick={() => go([MY_DRIVE])}>
                내 드라이브
              </button>
            </div>
            {folders.length > 1 && <button className="quiet" onClick={() => go(folders.slice(0, -1))}>위 폴더로</button>}
          </div>
          <p className="muted">{listing ? place : "불러오는 중…"}</p>
          {listing?.files.length === 0 && <p>파일이 없습니다.</p>}
          <ul>
            {listing?.files.map((file) => (
              <li key={file.id}>
                <button className="quiet row" aria-current={file.id === params.file} title={file.name} onClick={() => choose(file)}>
                  {file.folder ? <FolderIcon /> : <DocumentIcon />}
                  <span className="documents-name">
                    {file.name} {!file.folder && <small>{kindOf(file)}</small>}
                  </span>
                </button>
              </li>
            ))}
          </ul>
          {listing?.more && <p className="muted">더 있습니다. 찾기로 좁혀 보세요.</p>}
          <footer className="muted">
            {account}
            <button className="quiet muted" onClick={() => void run(async () => { await invoke("drive_disconnect"); onSignedOut(); })}>연결 끊기</button>
          </footer>
        </nav>
        <section>
          {error && (
            <p className="error" role="alert">
              {error}
            </p>
          )}
          {opened ? (
            <FileView
              {...opened}
              draft={draft?.id === opened.file.id ? draft : undefined}
              busy={busy}
              onDraft={(draft) => setParams({ draft })}
              onSave={save}
              onCopy={copy}
              onLink={onLink}
            />
          ) : (
            !error && <p>{params.file ? "불러오는 중…" : "파일을 고르세요."}</p>
          )}
        </section>
      </div>
    </div>
  );
}

interface FileViewProps extends Opened {
  draft?: Draft;
  busy: boolean;
  onDraft(draft: Draft | undefined): void;
  onSave(draft: Draft): void;
  onCopy(file: DriveFile): void;
  onLink(url: string): void;
}

function FileView({ file, text, draft, busy, onDraft, onSave, onCopy, onLink }: FileViewProps) {
  const html = useMemo(
    () => (text !== null && isMarkdown(file) ? renderMarkdown("artifacts", "", text) : undefined),
    [file, text],
  );
  const limit = limitOf(file, text !== null);
  const follow = (event: MouseEvent) => {
    const link = (event.target as Element).closest("a");
    if (!link) return;
    // Following it would replace the whole app with that page.
    event.preventDefault();
    const url = link.getAttribute("href") ?? "";
    if (url.startsWith("https://")) onLink(url);
  };
  return (
    <>
      <header>
        <span className="documents-name">{file.name}</span>
        {draft ? (
          <>
            <button className="primary" disabled={busy} onClick={() => onSave(draft)}>
              Drive에 저장
            </button>
            <button disabled={busy} onClick={() => onDraft(undefined)}>
              되돌리기
            </button>
          </>
        ) : (
          <>
            {file.editable && text !== null && (
              <button onClick={() => onDraft({ id: file.id, text, seen: file.modified })}>고치기</button>
            )}
            {text !== null && (
              <button disabled={busy} title="Artifacts 폴더에 복사해 이 창의 에이전트가 읽을 수 있게 합니다" onClick={() => onCopy(file)}>
                에이전트에게 주기
              </button>
            )}
          </>
        )}
        <MoreMenu title="파일 메뉴">
          <button onClick={() => onLink(file.link)}>브라우저에서 열기</button>
        </MoreMenu>
      </header>
      {limit && <p className="muted">{limit}</p>}
      {draft ? (
        <textarea
          className="drive-draft"
          aria-label="파일 내용"
          value={draft.text}
          onChange={(event) => onDraft({ ...draft, text: event.target.value })}
        />
      ) : (
        text !== null && (
          <div className="documents-content" onClick={follow} onAuxClick={follow}>
            {html === undefined ? <pre className="documents-raw">{text}</pre> : <article dangerouslySetInnerHTML={{ __html: html }} />}
          </div>
        )
      )}
    </>
  );
}

export default definePane<DriveParams>({ title: "Google Drive", component: DrivePane });
