import { expect, test } from "nsh/test";
import type { TextViewBlock, TextViewDocument } from "nsh/base";
import { markdownSections } from "./Markdown";

const block = (n: number): TextViewBlock => ({ type: "paragraph", content: [{ type: "text", text: String(n) }] });
const longText = (): TextViewDocument => ({ blocks: Array.from({ length: 100 }, (_, n) => block(n)) });

test("long text keeps its block order, title spacing and inline links across pages", () => {
  const doc = longText();
  doc.blocks[8] = { type: "heading", level: 2, content: [{ type: "text", text: "Title" }] };
  doc.blocks[9] = { type: "paragraph", content: [{ type: "link", url: "https://example.org", content: [] }] };
  const pages = markdownSections(doc)?.flat();
  expect((pages?.length ?? 0) > 1).toBe(true);
  expect(pages?.slice(1).some(page => page.blocks[0]?.type === "heading")).toBe(false);
  expect(pages?.flatMap(page => page.blocks)).toEqual(doc.blocks);
});

test("footnotes stay in one document and nested controls remain outside recycled pages", () => {
  const doc = longText();
  expect(markdownSections({ ...doc, footnotes: [{ label: "a", index: 1, children: [block(0)] }] })).toBeUndefined();
  const details: TextViewBlock = { type: "details", summary: [], children: [block(0)] };
  doc.blocks[22] = { type: "blockquote", children: [{ type: "list", items: [{ children: [details] }] }] };
  const parts = markdownSections(doc);
  const fixed = parts?.flatMap(part => Array.isArray(part) ? [] : part.blocks);
  expect(fixed?.includes(doc.blocks[22])).toBe(true);
  expect(parts?.some(Array.isArray)).toBe(true);
  expect(parts?.flat().flatMap(part => part.blocks)).toEqual(doc.blocks);
});

test("a code block between two large sections stays mounted without breaking their order", () => {
  const code: TextViewBlock = { type: "codeBlock", code: "const value = 1" };
  const doc = { blocks: [...longText().blocks, code, ...longText().blocks] };
  const sections = markdownSections(doc);
  expect(sections?.map(Array.isArray)).toEqual([true, false, true]);
  expect(sections?.flat().flatMap(section => section.blocks)).toEqual(doc.blocks);
});
