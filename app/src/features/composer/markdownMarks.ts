import { markdownBlocks, markdownClasses, markdownWidgets, type MarkdownBlock, type MarkdownStyle, type RichDecoration, type RichNodeJSON, type RichRange } from "../../ui/RichEditor";

export type MarkdownSpan = { from: number; to: number; style: MarkdownStyle; widget?: keyof typeof markdownWidgets; block?: MarkdownBlock };

export const OBJECT = String.fromCodePoint(0xfffc);

type Inline = { pattern: RegExp; open: number; close: number; style: MarkdownStyle };

const inlines: Inline[] = [
  { pattern: /\*\*(?=\S)(.+?)(?<=\S)\*\*/g, open: 2, close: 2, style: "strong" },
  { pattern: /(?<![\p{L}\p{N}_])__(?=\S)(.+?)(?<=\S)__(?![\p{L}\p{N}_])/gu, open: 2, close: 2, style: "strong" },
  { pattern: /(?<!\*)\*(?=[^\s*])(.+?)(?<=[^\s*])\*(?!\*)/g, open: 1, close: 1, style: "emphasis" },
  { pattern: /(?<![\p{L}\p{N}_])_(?=[^\s_])(.+?)(?<=[^\s_])_(?![\p{L}\p{N}_])/gu, open: 1, close: 1, style: "emphasis" },
  { pattern: /~~(?=\S)(.+?)(?<=\S)~~/g, open: 2, close: 2, style: "strike" },
];

function covered(taken: [number, number][], from: number, to: number) {
  return taken.some(([start, end]) => from < end && to > start);
}

function syntax(range: RichRange | undefined, from: number, to: number): MarkdownStyle {
  return !range || (range.from < to && range.to > from) ? "syntax" : "concealed";
}

function inlineSpans(line: string, base: number, out: MarkdownSpan[], selection?: RichRange) {
  if (!/[`_*~[]/.test(line)) return;
  const taken: [number, number][] = [];
  const mark = (start: number, end: number, open: number, close: number, style: MarkdownStyle) => {
    const delimiter = syntax(selection, base + start, base + end);
    out.push({ from: base + start, to: base + start + open, style: delimiter });
    out.push({ from: base + start + open, to: base + end - close, style });
    out.push({ from: base + end - close, to: base + end, style: delimiter });
  };
  for (const match of line.matchAll(/(`+)([^`]|[^`].*?[^`])\1(?!`)/g)) {
    const start = match.index;
    const fence = (match[1] ?? "").length;
    const end = start + match[0].length;
    if (match[0].includes(OBJECT) || line[start - 1] === "\\") continue;
    taken.push([start, end]);
    mark(start, end, fence, fence, "code");
  }
  for (const match of line.matchAll(/\[([^\]\n]+)\]\(([^)\s]+)\)/g)) {
    const start = match.index;
    const end = start + match[0].length;
    if (covered(taken, start, end) || match[0].includes(OBJECT) || line[start - 1] === "\\") continue;
    taken.push([start, end]);
    const label = (match[1] ?? "").length;
    mark(start, end, 1, end - start - 1 - label, "link");
  }
  for (const rule of inlines) {
    for (const match of line.matchAll(rule.pattern)) {
      const start = match.index;
      const end = start + match[0].length;
      if (covered(taken, start, end) || match[0].includes(OBJECT) || line[start - 1] === "\\") continue;
      taken.push([start, start + rule.open], [end - rule.close, end]);
      mark(start, end, rule.open, rule.close, rule.style);
    }
  }
}

const CJK = /[\p{Script=Han}\p{Script=Hiragana}\p{Script=Katakana}\p{Script=Hangul}\u3000-\u303f\uff00-\uffef]/u;

function punctuationSpans(line: string, base: number, out: MarkdownSpan[]) {
  for (const match of line.matchAll(/[\u2018\u2019\u201c\u201d\u2026\u2014\u00b7]+/g)) {
    const start = match.index;
    const end = start + match[0].length;
    if (CJK.test(line[start - 1] ?? "") || CJK.test(line[end] ?? "")) {
      out.push({ from: base + start, to: base + end, style: "cjkPunctuation" });
    }
  }
}

const headings = ["heading1", "heading2", "heading3"] as const;
const LIST = /^(\s*)([-*+]|\d{1,9}[.)]|(?<=\s)(?:[a-z]|[ivx]{2,5})\.)(\s+)(\[[ xX]\]\s+)?/;
const CJK_LIST = /^(\s*)(\d{1,9}、)(\s*)/;

export function markdownSpans(lines: string[], offsets: number[], selection?: RichRange, boxes = false): MarkdownSpan[] {
  const out: MarkdownSpan[] = [];
  let fence: string | null = null;
  lines.forEach((line, index) => {
    const base = offsets[index] ?? 0;
    const end = base + line.length;
    punctuationSpans(line, base, out);
    const fenceRun = /^\s{0,3}(`{3,}|~{3,})/.exec(line)?.[1] ?? null;
    if (fence !== null) {
      if (fenceRun !== null && fenceRun[0] === fence[0] && fenceRun.length >= fence.length && line.trim() === fenceRun) {
        out.push({ from: base, to: end, style: "syntax", block: "fenceBottom" });
        fence = null;
      } else {
        out.push({ from: base, to: end, style: "fence", block: index === lines.length - 1 ? "fenceBottom" : "fence" });
      }
      return;
    }
    if (fenceRun !== null) {
      fence = fenceRun;
      out.push({ from: base, to: end, style: "syntax", block: index === lines.length - 1 ? "fenceOnly" : "fenceTop" });
      return;
    }
    const heading = /^(#{1,6})\s+(?=\S)/.exec(line);
    if (heading) {
      const marker = heading[0].length;
      out.push({ from: base, to: base + marker, style: syntax(selection, base, end) });
      out.push({ from: base + marker, to: end, style: headings[(heading[1] ?? "").length - 1] ?? "strong" });
      inlineSpans(line.slice(marker), base + marker, out, selection);
      return;
    }
    const quote = /^\s{0,3}>\s?/.exec(line);
    if (quote) {
      const marker = quote[0].length;
      if (end > base + marker && syntax(selection, base, base + marker) === "concealed") {
        out.push({ from: base, to: base + marker, style: "concealed", block: "quote" });
      } else out.push({ from: base, to: base + marker, style: "syntax" });
      if (end > base + marker) out.push({ from: base + marker, to: end, style: "quote" });
      inlineSpans(line.slice(marker), base + marker, out, selection);
      return;
    }
    const list = LIST.exec(line) ?? CJK_LIST.exec(line);
    if (list && !/^\s*([-*_])(\s*\1){2,}\s*$/.test(line)) {
      const [, lead = "", bullet = "", gap = ""] = list;
      const indent = lead.length;
      const marker = bullet.length;
      const from = base + indent;
      const to = from + marker;
      if (indent && !lead.includes("\t")) out.push({ from: base, to: from, style: "listIndent" });
      const task = list[4]?.trimEnd().length ?? 0;
      if (boxes && task && marker === 1 && syntax(selection, from, to + gap.length + task) === "concealed") {
        out.push({ from, to: to + gap.length + task, style: "concealed", widget: list[4]?.startsWith("[ ]") ? "box" : "boxDone" });
        inlineSpans(line.slice(list[0].length), base + list[0].length, out, selection);
        return;
      }
      if (marker === 1 && syntax(selection, from, to + gap.length) === "concealed") {
        out.push({ from, to, style: "concealed", widget: "bullet" });
      } else out.push({ from, to, style: "marker" });
      if (marker > 1 && gap === " ") {
        out.push({ from: to, to: to + 1, style: "markerGap" });
      }
      if (list[4]) {
        const box = indent + marker + gap.length;
        out.push({ from: base + box, to: base + box + 3, style: "marker" });
      }
      inlineSpans(line.slice(list[0].length), base + list[0].length, out, selection);
      return;
    }
    if (/^\s{0,3}([-*_])(\s*\1){2,}\s*$/.test(line)) {
      out.push({ from: base, to: end, style: "syntax" });
      return;
    }
    inlineSpans(line, base, out, selection);
  });
  return out.filter((span) => span.to > span.from || span.block);
}

export type DocumentLines = { lines: string[]; offsets: number[]; blocks: ReadonlyMap<number, number> };

export function documentLines(doc: RichNodeJSON): DocumentLines {
  const lines: string[] = [];
  const offsets: number[] = [];
  const blocks = new Map<number, number>();
  let pos = 0;
  for (const block of doc.content ?? []) {
    let line = "";
    let lineStart = pos + 1;
    let cursor = pos + 1;
    for (const node of block.content ?? []) {
      if (node.type === "text") {
        const text = node.text ?? "";
        line += text;
        cursor += text.length;
      } else if (node.type === "hardBreak") {
        lines.push(line);
        offsets.push(lineStart);
        line = "";
        cursor += 1;
        lineStart = cursor;
      } else {
        line += OBJECT;
        cursor += 1;
      }
    }
    lines.push(line);
    offsets.push(lineStart);
    if (lineStart === pos + 1) blocks.set(lineStart, cursor);
    pos = cursor + 1;
  }
  return { lines, offsets, blocks };
}

function decorations(spans: MarkdownSpan[], blocks: ReadonlyMap<number, number>): RichDecoration[] {
  const result: RichDecoration[] = [];
  for (const { from, to, style, widget, block } of spans) {
    const end = block && blocks.get(from);
    if (block && end !== undefined) result.push({ from: from - 1, to: end + 1, kind: "node", attrs: { class: markdownBlocks[block] } });
    if (to === from) continue;
    if (widget) result.push({ from, kind: "widget", widget, side: -1, spec: { class: markdownWidgets[widget] } });
    result.push({ from, to, kind: "inline", attrs: { class: markdownClasses[style] } });
  }
  return result;
}

export function createMarkdownDecorations(boxes = false) {
  let source: DocumentLines | undefined;
  let selection: RichRange | undefined;
  let previous: MarkdownSpan[] = [];
  return (range: RichRange, changed?: DocumentLines): RichDecoration[] | undefined => {
    if (changed) source = changed;
    if (!source || (!changed && selection?.from === range.from && selection.to === range.to)) return;
    selection = range;
    const { lines, offsets, blocks } = source;
    const next = markdownSpans(lines, offsets, range, boxes);
    if (!next.length) {
      source = undefined;
      if (!previous.length) return;
    }
    if (!changed && next.length === previous.length && next.every(({ from, to, style, widget, block }, index) => {
      const last = previous[index];
      return last?.from === from && last.to === to && last.style === style && last.widget === widget && last.block === block;
    })) return;
    previous = next;
    return decorations(next, blocks);
  };
}
