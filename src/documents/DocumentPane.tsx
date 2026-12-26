import { invoke } from "@tauri-apps/api/core";
import { type MouseEvent, type ReactNode, useEffect, useMemo, useState } from "react";
import type { PaneProps } from "../pane.ts";
import "./documents.css";
import { documentUrl, renderMarkdown, resolveLink, type Source } from "./markdown.ts";

interface Entry {
  path: string;
  modified_ms: number;
}

interface Listing {
  entries: Entry[];
  truncated: boolean;
}

export interface DocumentParams {
  path: string;
  raw: boolean;
}

interface Props extends PaneProps<DocumentParams> {
  source: Source;
  order: (a: Entry, b: Entry) => number;
  /** Shown when the folder has no documents. */
  empty: string;
  /** Which files to list. The others can still be shown. */
  only?: (entries: Entry[]) => Entry[];
  /** What to call a file instead of its name. */
  titleOf?: (path: string) => string | undefined;
  /** Shown beside the name of the open file. */
  actions?: (path: string) => ReactNode;
  /** Shown under the list. */
  footer?: ReactNode;
}

const REFRESH_MS = 3000;
const time = new Intl.DateTimeFormat("ko-KR", { dateStyle: "short", timeStyle: "short" });

export const byPath = (a: Entry, b: Entry) => a.path.localeCompare(b.path, "ko-KR");
export const newestFirst = (a: Entry, b: Entry) => b.modified_ms - a.modified_ms;

function useListing(source: Source, visible: boolean) {
  const [listing, setListing] = useState<Listing | null>(null);
  const [error, setError] = useState("");
  useEffect(() => {
    if (!visible) return;
    let stopped = false;
    let timer = 0;
    let previous = "";
    const refresh = async () => {
      try {
        const next = await invoke<Listing>("list_documents", { source });
        if (stopped) return;
        const key = JSON.stringify(next);
        if (key !== previous) setListing(next);
        previous = key;
        setError("");
      } catch (reason) {
        if (stopped) return;
        setError(String(reason));
      }
      timer = window.setTimeout(refresh, REFRESH_MS);
    };
    void refresh();
    return () => {
      stopped = true;
      window.clearTimeout(timer);
    };
  }, [source, visible]);
  return { listing, error };
}

/** Lists one folder of the window's space and shows the chosen file, rendered or as written. */
export function DocumentPane({ source, order, empty, only, titleOf, actions, footer, visible, params, setParams, notify }: Props) {
  const { listing, error } = useListing(source, visible);
  const [filter, setFilter] = useState("");
  const entries = useMemo(() => [...(listing?.entries ?? [])].sort(order), [listing, order]);
  const wanted = filter.normalize("NFC").toLowerCase();
  const shown = (only?.(entries) ?? entries).filter(({ path }) =>
    `${path} ${titleOf?.(path) ?? ""}`.normalize("NFC").toLowerCase().includes(wanted),
  );
  const current = entries.find(({ path }) => path === params.path);

  const openLink = (event: MouseEvent) => {
    const link = (event.target as Element).closest("a");
    if (!link || !current) return;
    // Following it would replace the whole app with that page.
    event.preventDefault();
    const target = resolveLink(source, current.path, link.getAttribute("href") ?? "");
    if (target?.kind === "external") {
      invoke("open_link", { url: target.url }).catch((reason) => notify(String(reason)));
    } else if (target && entries.some(({ path }) => path === target.path)) {
      setParams({ path: target.path });
    } else {
      notify(`링크한 문서가 없습니다: ${target?.path ?? link.textContent}`);
    }
  };

  return (
    <div className="documents">
      <div className="documents-body">
        <nav>
          <input
            type="search"
            aria-label="문서 찾기"
            placeholder="문서 찾기"
            value={filter}
            onChange={(event) => setFilter(event.target.value)}
          />
          {listing?.truncated && <p>문서가 많아 {entries.length}개만 보여 줍니다.</p>}
          {error && <p className="error" role="alert">{error}</p>}
          {listing && entries.length === 0 && !error && <p>{empty}</p>}
          <ul>
            {shown.map((entry) => (
              <li key={entry.path}>
                <button
                  className="quiet row"
                  aria-current={entry === current}
                  title={`${entry.path}\n${time.format(entry.modified_ms)}`}
                  onClick={() => setParams({ path: entry.path })}
                >
                  <Name path={entry.path} title={titleOf?.(entry.path)} />
                </button>
              </li>
            ))}
          </ul>
          {footer}
        </nav>
        <section>
          {current ? (
            <>
              <header>
                <Name path={current.path} title={titleOf?.(current.path)} />
                {actions?.(current.path)}
                <button className="quiet" aria-pressed={!params.raw} onClick={() => setParams({ raw: false })}>
                  보기
                </button>
                <button className="quiet" aria-pressed={!!params.raw} onClick={() => setParams({ raw: true })}>
                  원문
                </button>
              </header>
              <div className="documents-content" onClick={openLink} onAuxClick={openLink}>
                <Content source={source} entry={current} raw={!!params.raw} />
              </div>
            </>
          ) : (
            listing && entries.length > 0 && (
              <p>{params.path ? `파일이 없어졌습니다: ${params.path}` : "문서를 고르세요."}</p>
            )
          )}
        </section>
      </div>
    </div>
  );
}

function Name({ path, title }: { path: string; title?: string }) {
  if (title) return <span className="documents-name">{title}</span>;
  const parts = path.normalize("NFC").split("/");
  const name = parts.pop();
  return (
    <span className="documents-name">
      {parts.length > 0 && <small>{parts.join("/")}/</small>}
      {name}
    </span>
  );
}

function Content({ source, entry, raw }: { source: Source; entry: Entry; raw: boolean }) {
  const { path, modified_ms } = entry;
  if (!raw && /\.html?$/i.test(path)) {
    // Never add allow-same-origin: the page would then share the app's origin rights.
    return (
      <iframe
        key={`${path} ${modified_ms}`}
        title={path}
        sandbox="allow-scripts"
        referrerPolicy="no-referrer"
        src={`${documentUrl(source, path)}?v=${modified_ms}`}
      />
    );
  }
  return <TextContent key={path} source={source} entry={entry} raw={raw} />;
}

function TextContent({ source, entry, raw }: { source: Source; entry: Entry; raw: boolean }) {
  const { path, modified_ms } = entry;
  const [text, setText] = useState<string | null>(null);
  const [error, setError] = useState("");
  useEffect(() => {
    let stopped = false;
    invoke<string>("read_document", { source, path }).then(
      (next) => {
        if (stopped) return;
        setText(next);
        setError("");
      },
      (reason) => {
        if (!stopped) setError(String(reason));
      },
    );
    return () => {
      stopped = true;
    };
  }, [source, path, modified_ms]);
  const html = useMemo(
    () => (raw || text === null ? "" : renderMarkdown(source, path, text)),
    [source, path, text, raw],
  );
  if (error) return <p className="error" role="alert">{error}</p>;
  if (raw) return <pre className="documents-raw">{text}</pre>;
  return <article dangerouslySetInnerHTML={{ __html: html }} />;
}
