import { invoke } from "@tauri-apps/api/core";
import { type RefObject, useEffect, useRef, useState } from "react";
import { CloseIcon, DocumentIcon } from "../icons.tsx";
import { type Attached, copyOf, isPicture, pictureUrl } from "./model.ts";

/** A file that was picked and not sent yet. */
export interface Picked {
  file: File;
  /** Shows a picture before the app has a copy. */
  preview: string | null;
  /** The ID of the app's copy, once it has one. */
  id?: string;
}

/** As in src-tauri/src/attachments.rs and documents.rs. */
const MOST_FILES = 10;
const MOST_MEGABYTES = 20;

/** Adds what fits, and says why the rest does not. */
export function pick(known: Picked[], files: File[]): { picked: Picked[]; problem: string } {
  const small = files.filter(({ size }) => size <= MOST_MEGABYTES * 1024 * 1024);
  const added = small.slice(0, MOST_FILES - known.length);
  const problems = [];
  if (small.length < files.length) problems.push(`${MOST_MEGABYTES}MB가 넘는 파일은 붙일 수 없습니다.`);
  if (added.length < small.length) problems.push(`파일은 한 번에 ${MOST_FILES}개까지 붙일 수 있습니다.`);
  const picked = added.map((file) => ({ file, preview: isPicture(file.name) ? URL.createObjectURL(file) : null }));
  return { picked: [...known, ...picked], problem: problems.join(" ") };
}

export const drop = ({ preview }: Picked) => void (preview && URL.revokeObjectURL(preview));

/** Has the app keep copies. A second try sends only what is missing. */
export async function upload(picked: Picked[]): Promise<{ id: string; name: string }[]> {
  const sent = [];
  for (const one of picked) {
    const { name } = one.file;
    one.id ??= await invoke<string>("chat_attach", new Uint8Array(await one.file.arrayBuffer()), {
      headers: { name: encodeURIComponent(name) },
    });
    sent.push({ id: one.id, name });
  }
  return sent;
}

/** What was copied. Office programs put a picture of the text beside the text, and then the text is meant. */
export function pasted({ files, types }: DataTransfer): File[] {
  return types.includes("text/plain") && types.includes("text/html") ? [] : [...files];
}

const hasFiles = (event: DragEvent) => event.dataTransfer?.types.includes("Files") ?? false;

/** Takes files that are dropped on the conversation around `inside`. Returns whether some are over it. */
export function useDrop(inside: RefObject<HTMLElement | null>, onFiles: (files: File[], folders: boolean) => void): boolean {
  const [over, setOver] = useState(false);
  const latest = useRef(onFiles);
  latest.current = onFiles;
  useEffect(() => {
    const place = inside.current!.closest<HTMLElement>(".chat")!;
    let timer = 0;
    const onOver = (event: DragEvent) => {
      if (!hasFiles(event)) return;
      event.preventDefault();
      event.dataTransfer!.dropEffect = "copy";
      setOver(true);
      // It comes again and again while they are here, and the event for leaving also comes between two children.
      clearTimeout(timer);
      timer = window.setTimeout(setOver, 300, false);
    };
    const onDrop = (event: DragEvent) => {
      if (!hasFiles(event)) return;
      event.preventDefault();
      clearTimeout(timer);
      setOver(false);
      const items = [...event.dataTransfer!.items].filter(({ kind }) => kind === "file");
      const plain = items.filter((item) => !item.webkitGetAsEntry()?.isDirectory);
      const files = plain.flatMap((item) => item.getAsFile() ?? []);
      latest.current(files, plain.length < items.length);
    };
    place.addEventListener("dragover", onOver);
    place.addEventListener("drop", onDrop);
    return () => {
      clearTimeout(timer);
      place.removeEventListener("dragover", onOver);
      place.removeEventListener("drop", onDrop);
    };
  }, [inside]);
  return over;
}

/** Without this, a file dropped beside the conversation would open in place of the app. */
export function refuseStrayFiles(): void {
  for (const kind of ["dragover", "drop"] as const)
    window.addEventListener(kind, (event) => {
      if (!hasFiles(event) || event.defaultPrevented) return;
      event.preventDefault();
      event.dataTransfer!.dropEffect = "none";
    });
}

export function PickedFiles({ files, disabled, onRemove }: { files: Picked[]; disabled: boolean; onRemove(file: Picked): void }) {
  if (files.length === 0) return null;
  return (
    <ul className="files" aria-label="붙인 파일">
      {files.map((one, index) => (
        <li key={index} className="file">
          {one.preview ? <img src={one.preview} alt="" /> : <DocumentIcon />}
          <span title={one.file.name}>{one.file.name}</span>
          <button type="button" className="quiet" aria-label={`${one.file.name} 빼기`} title="빼기" disabled={disabled} onClick={() => onRemove(one)}>
            <CloseIcon />
          </button>
        </li>
      ))}
    </ul>
  );
}

/** What was sent along with a turn. */
export function SentFiles({ files, run }: { files: Attached[]; run(action: Promise<void>): void }) {
  return (
    <ul className="files" aria-label="붙인 파일">
      {files.map(({ name, path }) => (
        <li key={path}>
          <button
            className={isPicture(path) ? "quiet picture" : "quiet file"}
            title={`${name}. 누르면 Finder에서 보여 줍니다`}
            onClick={() => run(invoke("chat_show_file", { id: copyOf(path)[0] }))}
          >
            {isPicture(path) ? <img src={pictureUrl(path)} alt={name} /> : <><DocumentIcon /><span>{name}</span></>}
          </button>
        </li>
      ))}
    </ul>
  );
}
