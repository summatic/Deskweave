/** Mirrors `Preferences` in src-tauri/src/preferences.rs. No DOM here, for the tests. */
export interface Preferences {
  notices: Notices;
  runs_per_hour: number;
}

export interface Notices {
  answer: boolean;
  done: boolean;
  stuck: boolean;
  sound: boolean;
  /** In minutes since midnight. */
  quiet: Quiet | null;
}

export interface Quiet {
  from: number;
  to: number;
}

export const USUAL_QUIET: Quiet = { from: 22 * 60, to: 8 * 60 };

/** For a time field, such as "22:00". */
export function clockText(minutes: number): string {
  const two = (value: number) => String(value).padStart(2, "0");
  return `${two(Math.floor(minutes / 60))}:${two(minutes % 60)}`;
}

/** Null while the field is not filled in. */
export function minutesOf(text: string): number | null {
  const [, hours, minutes] = /^(\d\d):(\d\d)/.exec(text) ?? [];
  return hours === undefined ? null : Number(hours) * 60 + Number(minutes);
}

export function sizeText(bytes: number): string {
  if (bytes < 1000 ** 2) return `${Math.ceil(bytes / 1000)}KB`;
  if (bytes < 1000 ** 3) return `${Math.round(bytes / 1000 ** 2)}MB`;
  return `${(bytes / 1000 ** 3).toFixed(1)}GB`;
}
