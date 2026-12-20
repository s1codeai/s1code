import { groupBy, partitionPoint } from "../../lib/collections";
import type { DiffLineRange } from "../../ui/PatchView";
import { diffRows } from "../workbench/selection";

type Side = DiffLineRange["side"];
type Span = { file: number; first: number; index: number; count: number };

function position(spans: Span[], index: number) {
  const span = spans[partitionPoint(spans, entry => entry.index + entry.count <= index)];
  return span && span.index <= index ? { file: span.file, line: span.first + index - span.index } : undefined;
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
  const byFile = {
    old: groupBy(spans.old, span => span.file),
    new: groupBy(spans.new, span => span.file),
  };
  const contexts = new Map<number, Record<Side, number[]>>();
  function contextLines(file: number, side: Side) {
    let lines = contexts.get(file);
    if (!lines) {
      const chunk = chunks[file];
      if (!chunk) return;
      lines = { old: [], new: [] };
      for (const row of diffRows(chunk)) {
        if (row.old === null || row.new === null) continue;
        lines.old.push(row.old);
        lines.new.push(row.new);
      }
      lines.old.sort((a, b) => a - b);
      lines.new.sort((a, b) => a - b);
      contexts.set(file, lines);
    }
    return lines[side];
  }
  function index(file: number, side: Side, line: number) {
    const span = byFile[side].get(file)?.find(entry => entry.first <= line && line < entry.first + entry.count);
    return span ? span.index + line - span.first : undefined;
  }
  return {
    index,
    range(range: DiffLineRange) {
      const from = position(spans[range.side], range.start);
      const to = position(spans[range.side], range.end);
      if (!from || !to || from.file !== to.file) return;
      if (to.line - from.line !== range.end - range.start) return;
      return { file: to.file, line: to.line, startLine: from.line === to.line ? undefined : from.line };
    },
    excerpt(file: number, range: DiffLineRange) {
      const { side } = range;
      const start = index(file, side, range.start);
      const end = index(file, side, range.end);
      if (start === undefined || end === undefined || end < start || end - start !== range.end - range.start) return;
      const context = contextLines(file, side);
      if (!context) return;
      const next = context[partitionPoint(context, line => line < range.start)];
      if (next !== undefined && next <= range.end) return;
      return { side, start, end };
    },
  };
}

export { patchChunks } from "../workbench/patch";

export function isTestPath(path: string) {
  return /(^|\/)(tests?|__tests__|specs?)(\/|$)|(?:[._-](?:test|spec)s?\.[^/]+|\/test_[^/]+)$/i.test(path);
}

export function diffChunkPath(chunk: string) {
  const header = chunk.split("\n", 1)[0] ?? "";
  const next = /^\+\+\+ b\/(.+)$/m.exec(chunk)?.[1] ?? /^--- a\/(.+)$/m.exec(chunk)?.[1];
  return (next ?? header.split(" b/").at(-1) ?? "").split("\t")[0] ?? "";
}
