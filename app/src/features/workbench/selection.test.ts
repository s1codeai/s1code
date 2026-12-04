import { expect, test } from "nsh/test";
import { diffRecord, fileRecord, terminalRecord } from "./selection";

test("file selections keep range, language and original whitespace", () => {
  expect(fileRecord("src/app.ts", "a\nb\t\n\n", 1, 2)).toEqual({
    kind: "review-comment",
    label: "app.ts L2 to L3",
    sectionId: "file:src/app.ts",
    sectionTitle: "File comment",
    filePath: "src/app.ts",
    startIndex: 1,
    endIndex: 2,
    rangeLabel: "L2 to L3",
    text: "",
    diff: "b\t\n",
    fenceLanguage: "ts",
  });
});

test("a joined diff range resolves to its file and the selected unified patch rows", () => {
  const patch = [
    "diff --git a/first.txt b/first.txt",
    "@@ -1 +1 @@",
    "-old",
    "+new",
    "diff --git a/app.ts b/app.ts",
    "@@ -10,3 +12,4 @@",
    " first",
    "-old",
    "+first add",
    "+second add",
    " last",
  ].join("\n");
  expect(diffRecord(patch, ["first.txt", "app.ts"], { side: "new", start: 2, end: 3 })).toEqual({
    kind: "review-comment",
    label: "app.ts +13 to +14",
    sectionId: "diff:app.ts",
    sectionTitle: "Diff comment",
    filePath: "app.ts",
    startIndex: 2,
    endIndex: 3,
    rangeLabel: "+13 to +14",
    text: "",
    diff: "@@ -0,0 +13,2 @@\n+first add\n+second add",
    fenceLanguage: "diff",
  });
  expect(diffRecord(patch, ["first.txt", "app.ts"], { side: "new", start: 0, end: 2 })).toBe(null);
});

test("terminal selections normalize line endings and retain the captured scrollback position", () => {
  const snapshot = "one\na\nb\n\na\nb\n";
  expect(terminalRecord("term_1", 1, "\r\na\r\nb\r\n", snapshot, 3)).toEqual({
    kind: "terminal",
    terminalId: "term_1",
    terminalLabel: "Terminal 1",
    label: "Terminal 1 lines 2-3",
    lineStart: 2,
    lineEnd: 3,
    text: "a\nb",
  });
  expect(terminalRecord("term_1", 1, "\r\n", snapshot)).toBe(null);
});
