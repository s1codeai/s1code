export type PatchHunk = { oldStart: number; oldLines: number; newStart: number; newLines: number; lines: string[] };
export type PatchEdit = { path: string; turnId: string; hunks: PatchHunk[] };

export function relativeTo(path: string, root: string | undefined): string {
  if (!root) return path;
  const base = root.endsWith("/") ? root : `${root}/`;
  return path.startsWith(base) ? path.slice(base.length) : path;
}

export function turnPatch(edits: PatchEdit[], turnId: string | null, root?: string): string {
  const chosen = turnId === null ? edits : edits.filter((edit) => edit.turnId === turnId);
  const byPath = new Map<string, PatchHunk[]>();
  for (const edit of chosen) {
    const path = relativeTo(edit.path, root);
    byPath.set(path, [...(byPath.get(path) ?? []), ...edit.hunks]);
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

export function turnsWithEdits(edits: PatchEdit[]): string[] {
  const seen: string[] = [];
  for (const edit of edits) if (!seen.includes(edit.turnId)) seen.push(edit.turnId);
  return seen;
}

export function compactCount(value: number): string {
  if (value < 1000) return String(value);
  const scaled = value / 1000;
  return `${scaled >= 10 ? Math.round(scaled) : Math.round(scaled * 10) / 10}k`;
}
