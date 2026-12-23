/** Turns the patch of one file into rows. No DOM here, so that the tests can check it. */

export interface Row {
  kind: "same" | "added" | "removed" | "gap" | "note";
  /** Line numbers in the old and the new file. */
  old?: number;
  new?: number;
  text: string;
}

const HUNK = /^@@ -(\d+)(?:,\d+)? \+(\d+)(?:,\d+)? @@ ?(.*)$/;

export function parsePatch(patch: string): Row[] {
  const rows: Row[] = [];
  let oldLine = 0;
  let newLine = 0;
  const lines = patch.split("\n");
  if (lines.at(-1) === "") lines.pop();
  // What comes before the first hunk are the file's names, which the pane shows elsewhere.
  const start = lines.findIndex((line) => HUNK.test(line));
  if (start < 0) return rows;
  for (const line of lines.slice(start)) {
    const hunk = HUNK.exec(line);
    const text = line.slice(1);
    if (hunk) {
      oldLine = Number(hunk[1]);
      newLine = Number(hunk[2]);
      // Nothing is hidden above a hunk that starts the file.
      if (rows.length > 0 || Math.max(oldLine, newLine) > 1) rows.push({ kind: "gap", text: hunk[3] });
    } else if (line.startsWith("+")) {
      rows.push({ kind: "added", new: newLine++, text });
    } else if (line.startsWith("-")) {
      rows.push({ kind: "removed", old: oldLine++, text });
    } else if (line.startsWith("\\")) {
      rows.push({ kind: "note", text: "파일 끝에 줄바꿈 없음" });
    } else {
      rows.push({ kind: "same", old: oldLine++, new: newLine++, text });
    }
  }
  return rows;
}
