import { expect, test } from "nsh/test";
import { diffSelection, fileSelection, terminalRecord } from "./selection";

test("file selections keep range, language and original whitespace", () => {
  expect(fileSelection("a\nb\t\n\n")("src/app.ts", 1, 2)).toEqual({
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
  const read = diffSelection(patch);
  expect(read(["first.txt", "app.ts"], { side: "new", start: 2, end: 3 })).toEqual({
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
  expect(read(["first.txt", "app.ts"], { side: "new", start: 0, end: 2 })).toBe(null);
  const first = read(["first.txt", "app.ts"], { side: "old", start: 0, end: 0 });
  expect(first?.kind === "review-comment" && first.diff).toBe("@@ -1,1 +0,0 @@\n-old");
  expect(read(["first.txt"], { side: "old", start: 0, end: 0 })).toBe(null);
  expect(read(["first.txt", "app.ts"], { side: "new", start: 5, end: 5 })).toBe(null);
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

test("repeated file selections keep exact boundaries across CRLF, empty lines and surrogate pairs", () => {
  const contents = "Header\r\n\n文🙂\n" + "a".repeat(31_999) + "🙂x\ntrailing\n";
  const select = fileSelection(contents);
  const text = (from: number, to: number) => {
    const record = select("file.ts", from, to);
    return record.kind === "review-comment" ? record.diff : null;
  };
  expect(text(4, 5)).toBe("trailing\n");
  expect(text(0, 2)).toBe("Header\r\n\n文🙂");
  expect(text(1, 1)).toBe("");
  expect(text(3, 4)).toBe("a".repeat(31_999));
  expect(text(5, 5)).toBe("");
  expect(text(2, 2)).toBe("文🙂");
});

test("diff selections skip empty sides, reuse earlier files and reject ranges across files", () => {
  const paths = ["a", "b", "c"];
  const read = diffSelection([
    "diff --git a/a b/a", "@@ -1 +0,0 @@", "-gone",
    "diff --git a/b b/b", "@@ -0,0 +10 @@", "+new",
    "diff --git a/c b/c", "@@ -3 +4 @@", " same",
  ].join("\n"));
  expect(read(paths, { side: "new", start: 1, end: 1 })?.label).toBe("c 4");
  expect(read(paths, { side: "old", start: 0, end: 0 })?.label).toBe("a -1");
  expect(read(paths, { side: "new", start: 0, end: 0 })?.label).toBe("b +10");
  expect(read(paths, { side: "new", start: 0, end: 1 })).toBe(null);
});
