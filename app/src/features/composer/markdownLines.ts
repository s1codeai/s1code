export type LineEdit = { line: number; from: number; to: number; text: string };
export type LineChange = { edits: LineEdit[]; split?: string };
type Counter = "decimal" | "letter" | "roman";
type Item = { indent: string; marker: string; gap: string; task: string; number: number | null; counter: Counter; delimiter: string };

const ITEM = /^(\s*)([-*+]|(\d{1,9}|(?<=\s)(?:[a-z]|[ivx]{2,5})(?=\.))([.)]))([ \t]+)(\[[ xX]\][ \t]+)?/;
const CJK_ITEM = /^(\s*)((\d{1,9})(、))([ \t]*)/;
const QUOTE = /^\s{0,3}(?:>[ \t]?)+/;
const FENCE = /^\s{0,3}(`{3,}|~{3,})/;
const RULE = /^\s*([-*_])(\s*\1){2,}\s*$/;
const TAB = 4;
const ROMAN = ["", "i", "ii", "iii", "iv", "v", "vi", "vii", "viii", "ix"];

const roman = (number: number) => "x".repeat(Math.floor(number / 10)) + (ROMAN[number % 10] ?? "");
const letter = (number: number) => String.fromCodePoint(96 + Math.min(number, 26));
const writeCounter: Record<Counter, (number: number) => string> = { decimal: String, letter, roman };

function readCounter(digits: string): { counter: Counter; number: number } {
  if (/^\d/.test(digits)) return { counter: "decimal", number: Number(digits) };
  if (digits.length > 1 || digits === "i") {
    const tens = /^x*(?=[iv]|$)/.exec(digits)?.[0].length ?? 0;
    return { counter: "roman", number: tens * 10 + Math.max(0, ROMAN.indexOf(digits.slice(tens))) };
  }
  return { counter: "letter", number: (digits.codePointAt(0) ?? 97) - 96 };
}

function itemOf(line: string): Item | null {
  if (RULE.test(line)) return null;
  const match = ITEM.exec(line) ?? CJK_ITEM.exec(line);
  if (!match) return null;
  const [, indent = "", marker = "", digits, delimiter = "", gap = "", task = ""] = match;
  const read = digits === undefined ? null : readCounter(digits);
  return { indent, marker, gap, task, number: read?.number ?? null, counter: read?.counter ?? "decimal", delimiter };
}

const prefixOf = (item: Item) => item.indent + item.marker + item.gap + item.task;
const numbered = (item: Item, number: number): Item => ({ ...item, number, marker: writeCounter[item.counter](number) + item.delimiter });

function widthOf(space: string) {
  let width = 0;
  for (const char of space) width += char === "\t" ? TAB - width % TAB : 1;
  return width;
}

const levelOf = (item: Item) => widthOf(item.indent);

function numberIn(item: Item, counter: Counter): number | null {
  return counter === "letter" && item.counter === "roman" && item.marker.length === 2 ? item.marker.charCodeAt(0) - 96 : item.number;
}

export function fencedLines(lines: string[]): boolean[] {
  let fence: string | null = null;
  return lines.map((line) => {
    const run = FENCE.exec(line)?.[1];
    if (fence === null) {
      if (run) fence = run;
      return false;
    }
    if (run && run[0] === fence[0] && run.length >= fence.length && line.trim() === run) {
      fence = null;
      return false;
    }
    return true;
  });
}

export function continues(lines: string[], line: number): boolean {
  const text = lines[line] ?? "";
  if (fencedLines(lines)[line]) return /^\s/.test(text);
  return itemOf(text) !== null || QUOTE.test(text);
}

export function nests(lines: string[], first: number, last: number): boolean {
  const fenced = fencedLines(lines);
  for (let line = first; line <= last; line++) {
    if (!fenced[line] && itemOf(lines[line] ?? "")) return true;
  }
  return false;
}

function renumbered(lines: string[], from: number): LineEdit[] {
  const edits: LineEdit[] = [];
  const levels: { width: number; counter: Counter; next: number | null }[] = [];
  let start = from;
  while (start > 0 && itemOf(lines[start - 1] ?? "")) start--;
  for (let line = start; line < lines.length; line++) {
    const text = lines[line] ?? "";
    const item = itemOf(text);
    if (!item) {
      if (/^\s+\S/.test(text)) continue;
      break;
    }
    const width = levelOf(item);
    while ((levels.at(-1)?.width ?? -1) > width) levels.pop();
    let level = levels.at(-1);
    if (!level || level.width < width) {
      level = { width, counter: item.counter, next: item.number };
      levels.push(level);
    }
    const number = numberIn(item, level.counter);
    if (number === null || level.next === null) {
      level.next = number === null ? null : number + 1;
      continue;
    }
    const { marker } = numbered({ ...item, counter: level.counter }, level.next);
    if (line >= from && item.marker !== marker) {
      const at = item.indent.length;
      edits.push({ line, from: at, to: at + item.marker.length, text: marker });
    }
    level.next = (line >= from ? level.next : number) + 1;
  }
  return edits;
}

function rewritten(lines: string[], changes: ReadonlyMap<number, Item>): LineEdit[] {
  const next = lines.map((text, line) => {
    const item = changes.get(line);
    const old = item && itemOf(text);
    return old ? prefixOf(item) + text.slice(prefixOf(old).length) : text;
  });
  const moved = new Map(renumbered(next, Math.min(...changes.keys())).map((edit) => [edit.line, edit]));
  const edits: LineEdit[] = [];
  for (const [line, item] of changes) {
    const old = itemOf(lines[line] ?? "");
    if (!old) continue;
    const marker = moved.get(line)?.text ?? item.marker;
    moved.delete(line);
    edits.push({ line, from: 0, to: old.indent.length + old.marker.length, text: item.indent + marker });
  }
  return [...edits, ...moved.values()].sort((a, b) => a.line - b.line);
}

function parentOf(lines: string[], line: number, width: number): Item | null {
  for (let above = line - 1; above >= 0; above--) {
    const item = itemOf(lines[above] ?? "");
    if (!item) return null;
    if (levelOf(item) < width) return item;
  }
  return null;
}

function outdented(lines: string[], line: number, item: Item): Item | null {
  if (!item.indent) return null;
  const parent = parentOf(lines, line, levelOf(item));
  if (!parent) return { ...item, indent: "" };
  const next = { ...item, indent: parent.indent, marker: parent.marker, number: parent.number, counter: parent.counter, delimiter: parent.delimiter };
  return parent.number === null ? next : numbered(next, parent.number + 1);
}

function indented(lines: string[], line: number, item: Item): Item | null {
  const width = levelOf(item);
  for (let above = line - 1; above >= 0; above--) {
    const other = itemOf(lines[above] ?? "");
    if (!other || levelOf(other) < width) return null;
    if (levelOf(other) > width) {
      const sibling = parentOf(lines, above, levelOf(other));
      if (sibling && levelOf(sibling) > width) continue;
      const next = { ...item, indent: other.indent, marker: other.marker, number: other.number, counter: other.counter, delimiter: other.delimiter };
      return other.number === null ? next : numbered(next, other.number + 1);
    }
    const indent = other.indent + " ".repeat(other.marker.length + Math.max(1, other.gap.length));
    return item.number === null ? { ...item, indent } : numbered({ ...item, indent }, 1);
  }
  return null;
}

export function nest(lines: string[], first: number, last: number, outward: boolean): LineChange {
  const fenced = fencedLines(lines);
  const changes = new Map<number, Item>();
  const now = [...lines];
  for (let line = first; line <= last; line++) {
    const text = now[line] ?? "";
    const item = fenced[line] ? null : itemOf(text);
    const next = item && (outward ? outdented(now, line, item) : indented(now, line, item));
    if (!item || !next) continue;
    changes.set(line, next);
    now[line] = prefixOf(next) + text.slice(prefixOf(item).length);
  }
  return { edits: changes.size ? rewritten(lines, changes) : [] };
}

export function breakLine(lines: string[], line: number, column: number): LineChange | null {
  const text = lines[line] ?? "";
  if (fencedLines(lines)[line]) {
    const lead = /^\s*/.exec(text.slice(0, column))?.[0] ?? "";
    return lead ? { edits: [], split: lead } : null;
  }
  const item = itemOf(text);
  if (!item) {
    const quote = QUOTE.exec(text)?.[0];
    if (!quote || column < quote.length) return null;
    if (!text.slice(quote.length).trim()) return { edits: [{ line, from: 0, to: text.length, text: "" }] };
    return { edits: [], split: quote.endsWith(" ") ? quote : `${quote} ` };
  }
  const prefix = prefixOf(item);
  if (column < prefix.length) return null;
  if (!text.slice(prefix.length).trim()) {
    const outer = outdented(lines, line, item);
    if (!outer) return { edits: [{ line, from: 0, to: text.length, text: "" }] };
    return { edits: rewritten(lines, new Map([[line, outer]])) };
  }
  const following = item.number === null ? item : numbered(item, item.number + 1);
  const next = { ...following, task: item.task && "[ ] " };
  const grown = [...lines.slice(0, line), text.slice(0, column), prefixOf(next) + text.slice(column), ...lines.slice(line + 1)];
  const edits = renumbered(grown, line + 1);
  const own = edits.find((edit) => edit.line === line + 1);
  return {
    edits: edits.filter((edit) => edit !== own).map((edit) => ({ ...edit, line: edit.line - 1 })),
    split: prefixOf(own ? { ...next, marker: own.text } : next),
  };
}

export type LineStyle = "heading" | "bullet" | "check" | "quote" | "text";

const LINE_MARKS: Record<LineStyle, string> = { heading: "## ", bullet: "- ", check: "- [ ] ", quote: "> ", text: "" };
const HEADING = /^#{1,6}\s+/;

export function styleLines(lines: string[], first: number, last: number, style: LineStyle): LineChange {
  const fenced = fencedLines(lines);
  const all = Array.from({ length: last - first + 1 }, (_, at) => first + at).filter((line) => !fenced[line]);
  const old = (line: number) => {
    const text = lines[line] ?? "";
    const item = itemOf(text);
    return item ? prefixOf(item) : (HEADING.exec(text) ?? QUOTE.exec(text))?.[0] ?? "";
  };
  const wanted = LINE_MARKS[style];
  const next = all.every((line) => old(line).trimStart() === wanted) ? "" : wanted;
  return { edits: all.filter((line) => old(line) !== next).map((line) => ({ line, from: 0, to: old(line).length, text: next })) };
}
