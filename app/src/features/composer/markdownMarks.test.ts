import { expect, test } from "nsh/test";
import { createMarkdownDecorations, documentLines, markdownSpans, OBJECT, type MarkdownSpan } from "./markdownMarks";

test("plain edits and caret moves within the same markup avoid extra editor transactions", () => {
  const decorate = createMarkdownDecorations();
  const doc = (text: string) => ({ type: "doc", content: [{ type: "paragraph", content: [{ type: "text", text }] }] });
  const written = (text: string) => documentLines(doc(text));
  const at = (position: number) => ({ from: position, to: position });
  expect(decorate(at(1))).toBeUndefined();
  expect(decorate(at(1), written("a plain message"))).toBeUndefined();
  expect(decorate(at(5))).toBeUndefined();
  const bold = written("**bold** word");
  expect(decorate(at(4), bold)?.length).toBe(3);
  expect(decorate(at(5))).toBeUndefined();
  const concealed = decorate(at(12));
  expect(concealed?.length).toBe(3);
  expect(decorate(at(13))).toBeUndefined();
  expect(decorate(at(13), bold)).toEqual(concealed);
  expect(decorate(at(1), written("plain"))).toEqual([]);
  expect(decorate(at(2))).toBeUndefined();
});

const styled = (line: string) =>
  markdownSpans([line], [0]).map((span: MarkdownSpan) => `${span.style}:${line.slice(span.from, span.to)}`);

test("inline markdown keeps its delimiters and styles the text between them", () => {
  expect(styled("say **bold** and `code` now")).toEqual([
    "syntax:`", "code:code", "syntax:`",
    "syntax:**", "strong:bold", "syntax:**",
  ]);
  expect(styled("an *em* and ~~gone~~")).toEqual(["syntax:*", "emphasis:em", "syntax:*", "syntax:~~", "strike:gone", "syntax:~~"]);
  expect(styled("see [docs](https://nsh.dev)")).toEqual(["syntax:[", "link:docs", "syntax:](https://nsh.dev)"]);
  expect(styled("snake_case_name and 2 * 3 * 4")).toEqual([]);
  expect(styled("`**not bold**`")).toEqual(["syntax:`", "code:**not bold**", "syntax:`"]);
});

test("curly quotes, ellipses and dashes next to CJK text take a CJK font", () => {
  expect(styled("修复\u201c侧栏\u201d问题\u2026\u2026")).toEqual(["cjkPunctuation:\u201c", "cjkPunctuation:\u201d", "cjkPunctuation:\u2026\u2026"]);
  expect(styled("say \u201chello\u201d \u2014 done")).toEqual([]);
});

test("block markdown styles headings, quotes, list markers and fences", () => {
  expect(styled("## 标题，带标点")).toEqual(["syntax:## ", "heading2:标题，带标点"]);
  expect(styled("> quoted")).toEqual(["syntax:> ", "quote:quoted"]);
  expect(styled("  - [x] done")).toEqual(["listIndent:  ", "marker:-", "marker:[x]"]);
  expect(styled("12. step")).toEqual(["marker:12.", "markerGap: "]);
  expect(styled(`1. ${OBJECT}`)).toEqual(["marker:1.", "markerGap: "]);
  expect(styled("    a. step")).toEqual(["listIndent:    ", "marker:a.", "markerGap: "]);
  expect(styled("        iii. step")).toEqual(["listIndent:        ", "marker:iii.", "markerGap: "]);
  expect(styled("a. sentence")).toEqual([]);
  expect(styled("---")).toEqual(["syntax:---"]);
  const lines = ["```ts", "const a = **1**;", "```", "after"];
  const offsets = [0, 6, 23, 27];
  expect(markdownSpans(lines, offsets)).toEqual([
    { from: 0, to: 5, style: "syntax", block: "fenceTop" },
    { from: 6, to: 22, style: "fence", block: "fence" },
    { from: 23, to: 26, style: "syntax", block: "fenceBottom" },
  ]);
});

test("document positions skip block boundaries, mentions and hard breaks", () => {
  const doc = {
    type: "doc",
    content: [
      { type: "paragraph", content: [{ type: "text", text: "ask " }, { type: "mention", attrs: { id: "x", label: "X" } }, { type: "text", text: " **now**" }] },
      { type: "paragraph" },
      { type: "paragraph", content: [{ type: "text", text: "one" }, { type: "hardBreak" }, { type: "text", text: "# two" }] },
    ],
  };
  const { lines, offsets } = documentLines(doc);
  expect(lines).toEqual([`ask ${OBJECT} **now**`, "", "one", "# two"]);
  expect(offsets).toEqual([1, 16, 18, 22]);
  const spans = markdownSpans(lines, offsets);
  expect(spans[0]).toEqual({ from: 7, to: 9, style: "syntax" });
  expect(spans[1]).toEqual({ from: 9, to: 12, style: "strong" });
});

test("the caret reveals the Markdown unit it edits without exposing nearby delimiters", () => {
  const line = "**bold** and [docs](https://nsh.dev)";
  const styles = (at: number) => markdownSpans([line], [1], { from: at, to: at }).map((span) => span.style);
  expect(styles(4)).toEqual(["concealed", "link", "concealed", "syntax", "strong", "syntax"]);
  expect(styles(18)).toEqual(["syntax", "link", "syntax", "concealed", "strong", "concealed"]);
  expect(styles(line.length + 1)).toEqual(["concealed", "link", "concealed", "concealed", "strong", "concealed"]);
});

test("a page draws the box of a condition until the caret is at it", () => {
  const styles = (from: number) => markdownSpans(["- [ ] opens fast"], [1], { from, to: from }, true).map((span) => span.widget ?? span.style);
  expect(styles(12)).toEqual(["box"]);
  expect(styles(3)).not.toContain("box");
});
