/** Mirrors src-tauri/src/drive.rs. */
export interface DriveFile {
  id: string;
  name: string;
  mime: string;
  modified: string;
  link: string;
  folder: boolean;
  editable: boolean;
}

export interface DriveStatus {
  /** The Google client's keys are stored, so signing in again needs no typing. */
  known: boolean;
  /** Whose Drive it is, while signed in. */
  account: string | null;
}

/** Text that the user has changed and not saved. `seen` is the last change of the file that it starts from. */
export interface Draft {
  id: string;
  text: string;
  seen: string;
}

const KINDS: Record<string, string> = {
  "application/vnd.google-apps.folder": "폴더",
  "application/vnd.google-apps.document": "Google 문서",
  "application/vnd.google-apps.spreadsheet": "Google 스프레드시트",
  "application/vnd.google-apps.presentation": "Google 프레젠테이션",
  "application/pdf": "PDF",
};

export function kindOf({ name, mime }: DriveFile): string {
  const ending = /\.([a-z0-9]{1,5})$/i.exec(name)?.[1];
  return KINDS[mime] ?? ending?.toUpperCase() ?? (mime.startsWith("image/") ? "그림" : "파일");
}

/** Whether the text is Markdown, which Google also gives for its documents. */
export const isMarkdown = ({ name, mime }: DriveFile) =>
  mime === "text/markdown" || mime === "application/vnd.google-apps.document" || /\.(md|markdown)$/i.test(name);

/** Why a file has no text here, or a Google document cannot be changed. */
export function limitOf(file: DriveFile, hasText: boolean): string {
  if (!hasText) return "글이 아닌 파일이라 여기서는 볼 수 없습니다.";
  if (file.editable) return "";
  if (file.mime.endsWith(".spreadsheet")) return "첫 시트만 보입니다. 고치려면 브라우저에서 여세요.";
  if (file.mime.startsWith("application/vnd.google-apps.")) return "모양과 댓글을 지키려고 여기서는 읽기만 합니다. 고치려면 브라우저에서 여세요.";
  return "고칠 권한이 없는 파일입니다.";
}
