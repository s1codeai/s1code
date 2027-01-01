import { command, insertText, RichEditorPlugin, scrollIntoView, type RichEditorSession, type RichNodeJSON, type RichRange, type RichStepJSON } from "../../ui/RichEditor";
import { breakLine, continues, nest, nests, styleLines, type LineChange, type LineStyle } from "./markdownLines";
import { createMarkdownDecorations, documentLines, type DocumentLines } from "./markdownMarks";

export function selectionRange(session: RichEditorSession): RichRange {
  const { anchor = 1, head = anchor } = session.selection;
  return { from: Math.min(anchor, head), to: Math.max(anchor, head) };
}

function lineAt({ offsets }: DocumentLines, pos: number) {
  const line = Math.max(0, offsets.findLastIndex((offset) => offset <= pos));
  return { line, column: pos - (offsets[line] ?? 0) };
}

function changeLines(session: RichEditorSession, { offsets }: DocumentLines, { edits, split }: LineChange) {
  const { anchor = 1, head = anchor } = session.selection;
  const placed = edits.map(({ line, from, to, text }) => ({ from: (offsets[line] ?? 0) + from, to: (offsets[line] ?? 0) + to, text }));
  const steps: RichStepJSON[] = placed.map(({ from, to, text }) => ({
    stepType: "replace", from, to, slice: { content: text ? [{ type: "text", text }] : [] },
  }));
  const moved = (pos: number) => {
    let shift = 0;
    for (const { from, to, text } of placed) {
      if (to <= pos) shift += text.length - (to - from);
      else if (from < pos) return from + shift + text.length;
    }
    return pos + shift;
  };
  let selection = { type: "text", anchor: moved(anchor), head: moved(head) };
  if (split !== undefined) {
    const content = [{ type: "paragraph" }, { type: "paragraph", content: [{ type: "text", text: split }] }];
    steps.unshift({ stepType: "replace", from: head, to: head, slice: { content, openStart: 1, openEnd: 1 } });
    const caret = head + 2 + split.length;
    selection = { type: "text", anchor: caret, head: caret };
  }
  session.dispatch({ steps: steps.reverse(), selection });
  session.run(scrollIntoView());
}

const LINK = /^https?:\/\/\S+$/;

export function createMarkdownEditing(session: () => RichEditorSession, boxes = false) {
  const links = new RichEditorPlugin("markdown-preview").handlePaste((_, { text }) => {
    const { from, to } = selectionRange(session());
    const url = text.trim();
    const label = session().textBetween(from, to);
    if (!LINK.test(url) || label.length !== to - from || !label.trim() || /[\n[\]]/.test(label)) return false;
    return session().run(insertText(`[${label}](${url})`));
  });
  const linesNow = () => {
    const source = documentLines(session().getJSON());
    const { from, to } = selectionRange(session());
    return { source, first: lineAt(source, from), last: lineAt(source, to) };
  };
  const newline = new RichEditorPlugin("continue-line").captureKeys(["Enter", "Shift-Enter"], () => {
    const { source, first, last } = linesNow();
    const change = first.line === last.line && first.column === last.column ? breakLine(source.lines, first.line, first.column) : null;
    if (change) changeLines(session(), source, change);
    else session().run(command("splitBlock"));
  });
  const nestLines = (outward: boolean) => {
    const { source, first, last } = linesNow();
    if (!nests(source.lines, first.line, last.line)) return false;
    const change = nest(source.lines, first.line, last.line, outward);
    if (change.edits.length) changeLines(session(), source, change);
    return true;
  };
  const tab = new RichEditorPlugin("insert-tab").captureKeys(["Tab"], () => {
    if (!nestLines(false)) session().run(insertText("\t"));
  });
  const outdent = new RichEditorPlugin("outdent-line").captureKeys(["Shift-Tab"], () => nestLines(true));
  tab.capturing = true;
  const marks = createMarkdownDecorations(boxes);
  let written: DocumentLines = { lines: [], offsets: [], blocks: new Map() };
  const follow = (doc?: RichNodeJSON) => {
    if (doc) written = documentLines(doc);
    const range = selectionRange(session());
    const first = lineAt(written, range.from).line;
    const last = lineAt(written, range.to).line;
    newline.capturing = range.from === range.to && continues(written.lines, first);
    outdent.capturing = nest(written.lines, first, last, true).edits.length > 0;
    const next = marks(range, doc && written);
    if (next) session().setDecorations(links.key, next);
  };
  const style = (kind: LineStyle) => {
    const { source, first, last } = linesNow();
    changeLines(session(), source, styleLines(source.lines, first.line, last.line, kind));
    session().focus();
  };
  const wrap = (mark: string) => {
    const { from, to } = selectionRange(session());
    const text = session().textBetween(from, to);
    if (text.length !== to - from || text.includes("\n")) return;
    const bare = text.length > 2 * mark.length && text.startsWith(mark) && text.endsWith(mark);
    session().run(insertText(bare ? text.slice(mark.length, -mark.length) : `${mark}${text}${mark}`));
    session().focus();
  };
  return { tab, newline, outdent, links, follow, style, wrap };
}
