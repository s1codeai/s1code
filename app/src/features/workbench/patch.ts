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
