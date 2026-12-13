import type { DiffLineRange } from "../../ui/PatchView";

type Side = DiffLineRange["side"];
type Span = { file: number; first: number; index: number; count: number };

function position(spans: Span[], index: number) {
  const span = spans.find((span) => span.index <= index && index < span.index + span.count);
  return span ? { file: span.file, line: span.first + index - span.index } : undefined;
}

export function diffLines(chunks: string[]) {
  const spans: Record<Side, Span[]> = { old: [], new: [] };
  const offset = { old: 0, new: 0 };
  for (const [file, chunk] of chunks.entries()) {
    const size = { old: 0, new: 0 };
    for (const match of chunk.matchAll(/^@@ -(\d+)(?:,(\d+))? \+(\d+)(?:,(\d+))? @@/gm)) {
      const firsts = { old: Number(match[1]), new: Number(match[3]) };
      const counts = { old: Number(match[2] ?? 1), new: Number(match[4] ?? 1) };
      for (const side of ["old", "new"] as const) {
        if (counts[side]) spans[side].push({ file, first: firsts[side], index: offset[side] + size[side], count: counts[side] });
        size[side] += counts[side];
      }
    }
    offset.old += size.old;
    offset.new += size.new;
  }
  return {
    range(range: DiffLineRange) {
      const from = position(spans[range.side], range.start);
      const to = position(spans[range.side], range.end);
      if (!from || !to || from.file !== to.file) return;
      if (to.line - from.line !== range.end - range.start) return;
      return { file: to.file, line: to.line, startLine: from.line === to.line ? undefined : from.line };
    },
    index(file: number, side: Side, line: number) {
      const span = spans[side].find((span) => span.file === file && span.first <= line && line < span.first + span.count);
      return span ? span.index + line - span.first : undefined;
    },
  };
}

export function patchChunks(patch: string) {
  return patch.split(/(?=^diff --git )/m).filter(Boolean);
}

export function isTestPath(path: string) {
  return /(^|\/)(tests?|__tests__|specs?)(\/|$)|(?:[._-](?:test|spec)s?\.[^/]+|\/test_[^/]+)$/i.test(path);
}

export function diffChunkPath(chunk: string) {
  const header = chunk.split("\n", 1)[0] ?? "";
  const next = /^\+\+\+ b\/(.+)$/m.exec(chunk)?.[1] ?? /^--- a\/(.+)$/m.exec(chunk)?.[1];
  return (next ?? header.split(" b/").at(-1) ?? "").split("\t")[0] ?? "";
}
