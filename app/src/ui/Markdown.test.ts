import { expect, test } from "nsh/test";
import type { TextViewBlock, TextViewDocument } from "nsh/base";
import { markdownSections } from "./Markdown";
import { mayHaveHostLinks } from "./MessageLinks";

test("only potential Markdown links need the application-side link routing pass", () => {
  expect(mayHaveHostLinks("Result: ready.\n\n" + "Data: a string without a link.\n".repeat(400))).toBe(false);
  expect(mayHaveHostLinks("const value: u32 = 0;")).toBe(false);
  for (const text of [
    "Visit http://localhost:4567 now", "Visit WWW.localhost:3456", "<HTTP://127.0.0.1:1200>",
    "[open](//[::1]:3000)", "[host][ref]\n\n[ref]: http://localhost", "[open](localhost:4321)",
    "Check [host](http&colon;//localhost:2345)", "<localhost:3456>",
  ]) expect(mayHaveHostLinks(text)).toBe(true);
});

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

test("a heading that a link names starts its own part and keeps the room above it", () => {
  const heading = (text: string, level: 1 | 2 = 2): TextViewBlock => ({ type: "heading", level, anchor: text.toLowerCase(), content: [{ type: "text", text }] });
  const short: TextViewDocument = { blocks: [heading("Guide", 1), block(1), heading("Usage"), block(2), heading("Notes"), block(3)] };
  expect(markdownSections(short)).toBeUndefined();
  expect(markdownSections(short, new Set(["guide"]))).toBeUndefined();
  const parts = markdownSections(short, new Set(["notes"]))?.flat();
  expect(parts?.map((part) => part.blocks.length)).toEqual([4, 2]);
  expect(parts?.map((part) => part.room)).toEqual([undefined, 20.75]);
  const long = longText();
  long.blocks[30] = heading("Notes");
  const pages = markdownSections(long, new Set(["notes"]))?.flat();
  expect(pages?.some((page) => page.blocks[0] === long.blocks[30])).toBe(true);
  expect(pages?.flatMap((page) => page.blocks)).toEqual(long.blocks);
});

test("footnotes follow long text as their own part and nested controls remain outside recycled pages", () => {
  const doc = longText();
  const footnotes = [{ label: "a", index: 1, children: [block(0)] }];
  const noted = markdownSections({ ...doc, footnotes });
  expect(noted?.some(Array.isArray)).toBe(true);
  expect(noted?.at(-1)).toEqual({ blocks: [], footnotes });
  const details: TextViewBlock = { type: "details", summary: [], children: [block(0)] };
  doc.blocks[22] = { type: "blockquote", children: [{ type: "list", items: [{ children: [details] }] }] };
  const parts = markdownSections(doc);
  const fixed = parts?.flatMap(part => Array.isArray(part) ? [] : part.blocks);
  expect(fixed?.includes(doc.blocks[22])).toBe(true);
  expect(parts?.some(Array.isArray)).toBe(true);
  expect(parts?.flat().flatMap(part => part.blocks)).toEqual(doc.blocks);
});

test("code and tables between the paragraphs of a long text never keep it mounted", () => {
  const code: TextViewBlock = { type: "codeBlock", code: "const value = 1" };
  const table: TextViewBlock = { type: "table", head: [], rows: [] };
  const doc = { blocks: longText().blocks.flatMap((text) => [text, code, table]) };
  const sections = markdownSections(doc);
  expect(sections?.map(Array.isArray)).toEqual([true]);
  expect(sections?.flat().flatMap(section => section.blocks)).toEqual(doc.blocks);
});
