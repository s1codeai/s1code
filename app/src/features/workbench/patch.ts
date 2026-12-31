import { relativePath } from "../thread/paths";

export type PatchHunk = { oldStart: number; oldLines: number; newStart: number; newLines: number; lines: string[] };
export type PatchEdit = { path: string; turnId: string; hunks: () => PatchHunk[] };

export function turnPatch(edits: PatchEdit[], turnId: string | null, root?: string): string {
  const chosen = turnId === null ? edits : edits.filter((edit) => edit.turnId === turnId);
  const byPath = new Map<string, PatchHunk[]>();
  for (const edit of chosen) {
    const path = relativePath(edit.path, root);
    const hunks = byPath.get(path);
    if (hunks) {
      for (const hunk of edit.hunks()) hunks.push(hunk);
    } else byPath.set(path, [...edit.hunks()]);
  }
  const out: string[] = [];
  for (const [path, hunks] of byPath) {
    if (hunks.length === 0) continue;
    out.push(`diff --git a/${path} b/${path}`, `--- a/${path}`, `+++ b/${path}`);
    for (const hunk of hunks) {
      out.push(`@@ -${hunk.oldStart},${hunk.oldLines} +${hunk.newStart},${hunk.newLines} @@`);
      for (const line of hunk.lines) out.push(line.length === 0 ? " " : line);
    }
  }
  return out.length === 0 ? "" : `${out.join("\n")}\n`;
}

export function turnsWithEdits(edits: PatchEdit[]): Set<string> {
  return new Set(edits.map((edit) => edit.turnId));
}

const nextFile = "\ndiff --git ";

export function patchLineTotals(patch: string): { added: number; removed: number } {
  let added = 0;
  let removed = 0;
  for (const chunk of patchChunks(patch)) {
    const start = chunk.indexOf("\n@@ ");
    if (start < 0) continue;
    for (const line of chunk.slice(start + 1).split("\n")) {
      if (line.startsWith("+")) added += 1;
      else if (line.startsWith("-")) removed += 1;
    }
  }
  return { added, removed };
}

export function hunkGaps(patch: string): number[] {
  let end = 1;
  return [...patch.matchAll(/^@@ -(\d+)(?:,(\d+))? \+\d+(?:,\d+)? @@/gm)].map((match) => {
    const lines = Number(match[2] ?? 1);
    const start = Number(match[1]) + (lines === 0 ? 1 : 0);
    const gap = Math.max(0, start - end);
    end = start + lines;
    return gap;
  });
}

export function patchChunks(patch: string) {
  const chunks: string[] = [];
  let start = 0;
  for (let at = patch.indexOf(nextFile); at >= 0; at = patch.indexOf(nextFile, start)) {
    chunks.push(patch.slice(start, at + 1));
    start = at + 1;
  }
  if (start < patch.length) chunks.push(patch.slice(start));
  return chunks;
}

const tabWidth = 4;
const wideCharacter = /[\u1100-\u115f\u2e80-\ua4cf\uac00-\ud7a3\uf900-\ufaff\ufe30-\ufe6f\uff01-\uff60\uffe0-\uffe6]/;
const plainLine = /^[ -~]*$/;

export function wrappedLines(line: string, columns: number): number {
  if (line.length <= columns && plainLine.test(line)) return 1;
  const cells: { blank: boolean; width: number }[] = [];
  let column = 0;
  for (const character of line) {
    const tab = character === "\t";
    const width = character.length > 1 || wideCharacter.test(character) ? 2 : 1;
    for (let left = tab ? tabWidth - column % tabWidth : 1; left > 0; left -= 1) {
      cells.push({ blank: tab || character === " ", width });
      column += width;
    }
  }
  if (column <= columns) return 1;
  const indent = Math.max(0, cells.findIndex((cell) => !cell.blank));
  let lines = 1;
  let start = 0;
  let used = 0;
  let gap = 0;
  for (const [index, cell] of cells.entries()) {
    while (!cell.blank && used > 0 && used + cell.width > columns) {
      start = gap > start ? gap : index;
      lines += 1;
      used = 0;
      for (let at = start; at < index; at += 1) used += cells[at]?.width ?? 0;
    }
    used += cell.width;
    if (cell.blank && index >= indent) gap = index + 1;
  }
  return lines;
}

export function patchRows(patch: string, split: boolean, columns: number): number {
  const sides = { "-": [] as number[], "+": [] as number[] };
  let rows = 0;
  const pair = () => {
    for (let index = 0; index < Math.max(sides["-"].length, sides["+"].length); index += 1) {
      rows += Math.max(sides["-"][index] ?? 0, sides["+"][index] ?? 0);
    }
    sides["-"] = [];
    sides["+"] = [];
  };
  const first = patch.indexOf("\n@@ ");
  if (first < 0) return 0;
  for (let start = first + 1; start < patch.length;) {
    const next = patch.indexOf("\n", start);
    const end = next < 0 ? patch.length : next;
    const mark = patch.charAt(start);
    if (mark === "@") {
      pair();
      rows += 1;
    } else if (mark !== "\\") {
      const lines = columns === Infinity ? 1 : wrappedLines(patch.slice(start + 1, end), columns);
      if (split && (mark === "-" || mark === "+")) sides[mark].push(lines);
      else {
        pair();
        rows += lines;
      }
    }
    start = end + 1;
  }
  pair();
  return rows;
}

export function lastPatchLine(patch: string): number {
  const match = /^@@ -(\d+)(?:,(\d+))? \+(\d+)(?:,(\d+))? @@/.exec(patch.slice(patch.lastIndexOf("\n@@ ") + 1));
  if (!match) return 0;
  return Math.max(Number(match[1]) + Number(match[2] ?? 1), Number(match[3]) + Number(match[4] ?? 1)) - 1;
}

const keptSplits = 3;
const splits: { patch: string; byPath: Map<string, string> }[] = [];

export function patchesByPath(patch: string): ReadonlyMap<string, string> {
  const at = splits.findIndex((entry) => entry.patch === patch);
  const [found] = at < 0 ? [] : splits.splice(at, 1);
  const split = found ?? { patch, byPath: new Map(patchChunks(patch).map((chunk) => [diffChunkPath(chunk), chunk])) };
  splits.unshift(split);
  splits.length = Math.min(splits.length, keptSplits);
  return split.byPath;
}

function unquotePath(path: string) {
  if (!path.startsWith('"')) return path.split("\t", 1)[0] ?? "";
  const escaped = /^"((?:[^"\\]|\\.)*)"/.exec(path)?.[1] ?? "";
  const escapes: Record<string, string> = { a: "\x07", b: "\b", t: "\t", n: "\n", v: "\v", f: "\f", r: "\r", '"': '"', "\\": "\\" };
  return escaped.replace(/(?:\\[0-7]{3})+|\\./g, (token) => {
    if (token.length === 2) return escapes[token[1] ?? ""] ?? token.slice(1);
    const octets = [...token.matchAll(/\\([0-7]{3})/g)].map((byte) => parseInt(byte[1] ?? "0", 8));
    return new TextDecoder().decode(Uint8Array.from(octets));
  });
}

export function diffChunkPath(chunk: string) {
  const meta = chunk.split("\n@@", 1)[0] ?? "";
  const path = /^\+\+\+ (?!\/dev\/null)(.+)$/m.exec(meta)?.[1]
    ?? /^--- (?!\/dev\/null)(.+)$/m.exec(meta)?.[1];
  if (path) return unquotePath(path).slice(2);
  const rename = /^(?:rename|copy) to (.+)$/m.exec(meta)?.[1];
  if (rename) return unquotePath(rename);
  const header = meta.split("\n", 1)[0] ?? "";
  const quoted = / ("b\/(?:[^"\\]|\\.)*")$/.exec(header)?.[1];
  if (quoted) return unquotePath(quoted).slice(2);
  return header.slice(header.lastIndexOf(" b/") + 3);
}
