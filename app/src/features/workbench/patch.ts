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

export function patchLineTotals(patch: string): { added: number; removed: number } {
  let added = 0;
  let removed = 0;
  for (const line of patch.split("\n")) {
    if (line.startsWith("+") && !line.startsWith("+++")) added += 1;
    else if (line.startsWith("-") && !line.startsWith("---")) removed += 1;
  }
  return { added, removed };
}

export function patchChunks(patch: string) {
  return patch.split(/(?=^diff --git )/m).filter(Boolean);
}
