import { partitionPoint } from "../../lib/collections";
import { baseName } from "../thread/paths";
import { patchChunks } from "./patch";

type ReviewRecord = {
  kind: "review-comment";
  label: string;
  sectionId: string;
  sectionTitle: string;
  filePath: string;
  startIndex: number;
  endIndex: number;
  rangeLabel: string;
  text: string;
  diff: string;
  fenceLanguage: string;
};

export type SelectionRecord =
  | ReviewRecord
  | { kind: "mention"; label: string; path: string }
  | { kind: "terminal"; label: string; terminalId: string; terminalLabel: string; lineStart: number; lineEnd: number; text: string };

const excerptLimit = 32_000;

function truncate(text: string, limit: number) {
  const tail = text.charCodeAt(limit - 1);
  return text.slice(0, tail >= 0xd800 && tail <= 0xdbff ? limit - 1 : limit);
}

export function recordText(record: SelectionRecord): string {
  switch (record.kind) {
    case "mention": return record.path;
    case "terminal": return record.text;
    case "review-comment":
      return record.fenceLanguage === "diff" ? record.diff.split("\n").slice(1).map((line) => line.slice(1)).join("\n") : record.diff;
  }
}

export function mentionRecord(path: string): SelectionRecord {
  return { kind: "mention", path, label: baseName(path) || path };
}

function reviewRecord(path: string, fields: Omit<ReviewRecord, "kind" | "filePath" | "label" | "text">): ReviewRecord {
  return {
    ...fields,
    kind: "review-comment",
    filePath: path,
    label: `${baseName(path) || path} ${fields.rangeLabel}`,
    sectionId: truncate(fields.sectionId, 255),
    text: "",
    diff: truncate(fields.diff, excerptLimit),
    fenceLanguage: truncate(fields.fenceLanguage, 64),
  };
}

export function fileSelection(contents: string) {
  const starts = [0];
  const offset = (line: number) => {
    let start = starts.at(-1) ?? 0;
    while (starts.length <= line) {
      const end = contents.indexOf("\n", start);
      if (end < 0) return contents.length + 1;
      start = end + 1;
      starts.push(start);
    }
    return starts[line] ?? contents.length;
  };
  return (path: string, startIndex: number, endIndex: number): SelectionRecord => {
    const rangeLabel = startIndex === endIndex ? `L${startIndex + 1}` : `L${startIndex + 1} to L${endIndex + 1}`;
    const extension = /\.([^.]+)$/.exec(baseName(path) || path)?.[1];
    const start = offset(startIndex);
    return reviewRecord(path, {
      sectionId: `file:${path}`,
      sectionTitle: "File comment",
      startIndex,
      endIndex,
      rangeLabel,
      diff: contents.slice(start, Math.min(offset(endIndex + 1) - 1, start + excerptLimit)),
      fenceLanguage: extension?.toLowerCase() ?? "text",
    });
  };
}

export function terminalRecord(terminalId: string, terminalNumber: number, text: string, snapshot: string, offset?: number | null): SelectionRecord | null {
  const normalized = text.replace(/\r\n/g, "\n");
  const excerpt = normalized.replace(/^\n+|\n+$/g, "");
  if (!excerpt) return null;
  const at = offset != null && snapshot.slice(offset, offset + normalized.length) === normalized
    ? offset
    : snapshot.lastIndexOf(normalized);
  if (at < 0) return null;
  const skipped = normalized.length - normalized.replace(/^\n+/, "").length;
  const lineStart = snapshot.slice(0, at + skipped).split("\n").length;
  const lineEnd = lineStart + excerpt.split("\n").length - 1;
  const terminalLabel = `Terminal ${terminalNumber}`;
  const label = lineStart === lineEnd ? `${terminalLabel} line ${lineStart}` : `${terminalLabel} lines ${lineStart}-${lineEnd}`;
  return { kind: "terminal", label, terminalId, terminalLabel, lineStart, lineEnd, text: truncate(excerpt, 64_000) };
}

type DiffRow = { text: string; old: number | null; new: number | null };
type DiffRange = { side: "old" | "new"; start: number; end: number };

export function diffRows(patch: string): DiffRow[] {
  const rows: DiffRow[] = [];
  let old = 0;
  let next = 0;
  let oldRemaining = 0;
  let newRemaining = 0;
  for (const line of patch.split("\n")) {
    const header = /^@@ -(\d+)(?:,(\d+))? \+(\d+)(?:,(\d+))? @@/.exec(line);
    if (header) {
      old = Number(header[1]);
      next = Number(header[3]);
      oldRemaining = Number(header[2] ?? 1);
      newRemaining = Number(header[4] ?? 1);
    } else if (oldRemaining || newRemaining) {
      const marker = line[0];
      if (marker !== "+" && marker !== "-" && marker !== " ") continue;
      rows.push({ text: line, old: marker === "+" ? null : old++, new: marker === "-" ? null : next++ });
      if (marker !== "+") oldRemaining -= 1;
      if (marker !== "-") newRemaining -= 1;
    }
  }
  return rows;
}

function diffRangeLabel(excerpt: DiffRow[], first: DiffRow, last: DiffRow): string {
  const firstNumber = first.new ?? first.old ?? 0;
  const lastNumber = last.new ?? last.old ?? 0;
  if (firstNumber > lastNumber) return `${excerpt.length} lines`;
  const prefix = excerpt.every((row) => row.text[0] === first.text[0]) ? first.text[0]?.trim() : "";
  const start = `${prefix ?? ""}${firstNumber}`;
  const end = `${prefix ?? ""}${lastNumber}`;
  return start === end ? start : `${start} to ${end}`;
}

type SideIndex = { start: number; rows: number[] };
type Section = { rows: DiffRow[]; old: SideIndex; new: SideIndex };

function indexSection(chunk: string, previous?: Section): Section {
  const start = (side: DiffRange["side"]) => previous ? previous[side].start + previous[side].rows.length : 0;
  const rows = diffRows(chunk);
  const old: SideIndex = { start: start("old"), rows: [] };
  const next: SideIndex = { start: start("new"), rows: [] };
  rows.forEach((row, index) => {
    if (row.old !== null) old.rows.push(index);
    if (row.new !== null) next.rows.push(index);
  });
  return { rows, old, new: next };
}

export function diffSelection(patch: string) {
  let chunks: string[] | undefined;
  const indexed: Section[] = [];
  return (paths: readonly string[], range: DiffRange): SelectionRecord | null => {
    chunks ??= patchChunks(patch).filter(part => part.trim());
    if (chunks.length !== paths.length) return null;
    const before = (entry: Section) => entry[range.side].start + entry[range.side].rows.length <= range.start;
    let index = partitionPoint(indexed, before);
    while (index === indexed.length) {
      const chunk = chunks[index];
      if (chunk === undefined) return null;
      const section = indexSection(chunk, indexed.at(-1));
      indexed.push(section);
      if (before(section)) index++;
    }
    const section = indexed[index];
    const path = paths[index];
    if (!section || path === undefined) return null;
    const side = section[range.side];
    const startIndex = side.rows[range.start - side.start];
    const endIndex = side.rows[range.end - side.start];
    if (startIndex === undefined || endIndex === undefined) return null;
    const excerpt = section.rows.slice(startIndex, endIndex + 1);
    const first = excerpt[0];
    const last = excerpt.at(-1);
    if (!first || !last) return null;
    const old = excerpt.flatMap(row => row.old === null ? [] : [row.old]);
    const next = excerpt.flatMap(row => row.new === null ? [] : [row.new]);
    return reviewRecord(path, {
      sectionId: `diff:${path}`,
      sectionTitle: "Diff comment",
      startIndex,
      endIndex,
      rangeLabel: diffRangeLabel(excerpt, first, last),
      diff: [`@@ -${old[0] ?? 0},${old.length} +${next[0] ?? 0},${next.length} @@`, ...excerpt.map(row => row.text)].join("\n"),
      fenceLanguage: "diff",
    });
  };
}
