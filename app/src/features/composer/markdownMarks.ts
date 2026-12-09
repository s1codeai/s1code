import { markdownClasses, type MarkdownStyle, type RichDecoration, type RichNodeJSON } from "../../ui/RichEditor";

export type MarkdownSpan = { from: number; to: number; style: MarkdownStyle };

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

function inlineSpans(line: string, base: number, out: MarkdownSpan[]) {
  const taken: [number, number][] = [];
  for (const match of line.matchAll(/(`+)([^`]|[^`].*?[^`])\1(?!`)/g)) {
    const start = match.index;
    const fence = (match[1] ?? "").length;
    const end = start + match[0].length;
    taken.push([start, end]);
    out.push({ from: base + start, to: base + start + fence, style: "syntax" });
    out.push({ from: base + start + fence, to: base + end - fence, style: "code" });
    out.push({ from: base + end - fence, to: base + end, style: "syntax" });
  }
  for (const match of line.matchAll(/\[([^\]\n]+)\]\(([^)\s]+)\)/g)) {
    const start = match.index;
    const end = start + match[0].length;
    if (covered(taken, start, end)) continue;
    taken.push([start, end]);
    const label = (match[1] ?? "").length;
    out.push({ from: base + start, to: base + start + 1, style: "syntax" });
    out.push({ from: base + start + 1, to: base + start + 1 + label, style: "link" });
    out.push({ from: base + start + 1 + label, to: base + end, style: "syntax" });
  }
  for (const rule of inlines) {
    for (const match of line.matchAll(rule.pattern)) {
      const start = match.index;
      const end = start + match[0].length;
      if (covered(taken, start, end) || match[0].includes(OBJECT)) continue;
      taken.push([start, start + rule.open], [end - rule.close, end]);
      out.push({ from: base + start, to: base + start + rule.open, style: "syntax" });
      out.push({ from: base + start + rule.open, to: base + end - rule.close, style: rule.style });
      out.push({ from: base + end - rule.close, to: base + end, style: "syntax" });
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

export function markdownSpans(lines: string[], offsets: number[]): MarkdownSpan[] {
  const out: MarkdownSpan[] = [];
  let fence: string | null = null;
  lines.forEach((line, index) => {
    const base = offsets[index] ?? 0;
    const end = base + line.length;
    punctuationSpans(line, base, out);
    const fenceRun = /^\s{0,3}(`{3,}|~{3,})/.exec(line)?.[1] ?? null;
    if (fence !== null) {
      if (fenceRun !== null && fenceRun[0] === fence[0] && fenceRun.length >= fence.length && line.trim() === fenceRun) {
        out.push({ from: base, to: end, style: "syntax" });
        fence = null;
      } else if (line.length > 0) {
        out.push({ from: base, to: end, style: "fence" });
      }
      return;
    }
    if (fenceRun !== null) {
      fence = fenceRun;
      out.push({ from: base, to: end, style: "syntax" });
      return;
    }
    const heading = /^#{1,6}\s+(?=\S)/.exec(line);
    if (heading) {
      const marker = heading[0].length;
      out.push({ from: base, to: base + marker, style: "syntax" });
      out.push({ from: base + marker, to: end, style: "heading" });
      inlineSpans(line.slice(marker), base + marker, out);
      return;
    }
    const quote = /^\s{0,3}>\s?/.exec(line);
    if (quote) {
      const marker = quote[0].length;
      out.push({ from: base, to: base + marker, style: "syntax" });
      if (end > base + marker) out.push({ from: base + marker, to: end, style: "quote" });
      inlineSpans(line.slice(marker), base + marker, out);
      return;
    }
    const list = /^(\s*)([-*+]|\d{1,9}[.)])(\s+)(\[[ xX]\]\s+)?/.exec(line);
    if (list && !/^\s*([-*_])(\s*\1){2,}\s*$/.test(line)) {
      const [, lead = "", bullet = "", gap = ""] = list;
      const indent = lead.length;
      const marker = bullet.length;
      out.push({ from: base + indent, to: base + indent + marker, style: "marker" });
      if (list[4]) {
        const box = indent + marker + gap.length;
        out.push({ from: base + box, to: base + box + 3, style: "marker" });
      }
      inlineSpans(line.slice(list[0].length), base + list[0].length, out);
      return;
    }
    if (/^\s{0,3}([-*_])(\s*\1){2,}\s*$/.test(line)) {
      out.push({ from: base, to: end, style: "syntax" });
      return;
    }
    inlineSpans(line, base, out);
  });
  return out.filter((span) => span.to > span.from);
}

export function documentLines(doc: RichNodeJSON): { lines: string[]; offsets: number[] } {
  const lines: string[] = [];
  const offsets: number[] = [];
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
    pos = cursor + 1;
  }
  return { lines, offsets };
}

export function markdownDecorations(doc: RichNodeJSON): RichDecoration[] {
  const { lines, offsets } = documentLines(doc);
  return markdownSpans(lines, offsets).map((span) => ({
    from: span.from,
    to: span.to,
    kind: "inline",
    attrs: { class: markdownClasses[span.style] },
  }));
}
