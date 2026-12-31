import { expect, test } from "nsh/test";
import { relativePath } from "../thread/paths";
import { diffChunkPath, hunkGaps, lastPatchLine, patchChunks, patchesByPath, patchLineTotals, patchRows, turnPatch, turnsWithEdits, type PatchEdit, wrappedLines } from "./patch";

const edits: PatchEdit[] = [
  { path: "/repo/src/a.ts", turnId: "t1", hunks: () => [{ oldStart: 1, oldLines: 1, newStart: 1, newLines: 1, lines: ["-old", "+new"] }] },
  { path: "/repo/src/b.ts", turnId: "t2", hunks: () => [{ oldStart: 3, oldLines: 0, newStart: 3, newLines: 1, lines: ["+added"] }] },
  { path: "/repo/src/a.ts", turnId: "t2", hunks: () => [{ oldStart: 9, oldLines: 1, newStart: 9, newLines: 1, lines: ["", "-x", "+y"] }] },
];

test("a turn patch keeps only that turn's edits, relative to the workspace", () => {
  const reads: string[] = [];
  const lazy = edits.map(edit => ({ ...edit, hunks: () => {
    reads.push(edit.turnId);
    return edit.hunks();
  } }));
  expect([...turnsWithEdits(lazy)]).toEqual(["t1", "t2"]);
  expect(reads).toEqual([]);
  const patch = turnPatch(lazy, "t2", "/repo");
  expect(reads).toEqual(["t2", "t2"]);
  expect(patch).toContain("diff --git a/src/b.ts b/src/b.ts");
  expect(patch).toContain("@@ -9,1 +9,1 @@\n \n-x\n+y");
  expect(patch).not.toContain("-old");
});

test("all turns merge hunks per file in first-seen order", () => {
  const patch = turnPatch(edits, null, "/repo");
  expect(patch.indexOf("a/src/a.ts")).toBeLessThan(patch.indexOf("a/src/b.ts"));
  expect(patch.match(/diff --git/g)?.length).toBe(2);
  expect(turnPatch([], null)).toBe("");
  expect(turnPatch(edits, null, "/repo")).toBe(patch);
  expect(edits[0]?.hunks().length).toBe(1);
});

test("helpers", () => {
  expect(relativePath("/repo/x", "/repo/")).toBe("x");
  expect(relativePath("/other/x", "/repo")).toBe("/other/x");
  expect([...turnsWithEdits(edits)]).toEqual(["t1", "t2"]);
});

test("hunk totals count changes that resemble patch headers", () => {
  const patch = "diff --git a/a b/a\n--- a/a\n+++ b/a\n@@ -1 +1 @@\n---old\n+++new\n";
  expect(patchLineTotals(patch)).toEqual({ added: 1, removed: 1 });
});

test("file headers keep quoted Unicode and renamed paths", () => {
  expect(diffChunkPath('diff --git "a/中文\\t.txt" "b/中文\\t.txt"\n--- "a/中文\\t.txt"\n+++ "b/中文\\t.txt"\n')).toBe("中文\t.txt");
  expect(diffChunkPath('diff --git "a/\\344\\270\\255.txt" "b/\\344\\270\\255.txt"\n')).toBe("中.txt");
  expect(diffChunkPath("diff --git a/old b/new file\nsimilarity index 100%\nrename from old\nrename to new file\n")).toBe("new file");
});

test("hunk gaps count source lines before and between hunks", () => {
  const patch = "@@ -2,3 +2,4 @@ fn one\n@@ -9 +10 @@ fn two\n";
  expect(hunkGaps(patch)).toEqual([1, 4]);
});

test("a patch splits only where a line starts a file", () => {
  const first = "diff --git a/a b/a\n@@ -1 +1 @@\n-x\r\n+a\rdiff --git b\u2028diff --git c\n";
  const second = "diff --git a/b b/b\n@@ -1 +1 @@\n+diff --git a/c b/c\n";
  expect(patchChunks(first + second)).toEqual([first, second]);
  expect(patchChunks(`warning\n${second}`)).toEqual(["warning\n", second]);
  expect(patchChunks("")).toEqual([]);
});

test("a wrapped line breaks after spaces and never after the indentation alone", () => {
  expect(wrappedLines("short", 10)).toBe(1);
  expect(wrappedLines("one two three", 8)).toBe(2);
  expect(wrappedLines("abcdefghijkl", 5)).toBe(3);
  expect(wrappedLines("    abcdefgh", 8)).toBe(2);
  expect(wrappedLines("exact fit   ", 9)).toBe(1);
  expect(wrappedLines("\tone", 6)).toBe(2);
  expect(wrappedLines("中文内容", 4)).toBe(2);
});

test("patch rows count separators, wrapped lines and paired sides", () => {
  const patch = "diff --git a/a b/a\n--- a/a\n+++ b/a\n@@ -1,3 +1,4 @@\n keep\n-old one\n+new one\n+a longer new line\n end\n\\ No newline at end of file\n";
  expect(patchRows(patch, false, Infinity)).toBe(6);
  expect(patchRows(patch, true, Infinity)).toBe(5);
  expect(patchRows(patch, false, 10)).toBe(7);
  expect(patchRows("diff --git a/a b/a\nrename from a\n", false, 10)).toBe(0);
  expect(lastPatchLine(patch)).toBe(4);
  expect(lastPatchLine("diff --git a/a b/a\n@@ -0,0 +1 @@\n+x\n")).toBe(1);
});

test("the same patch text is split once", () => {
  const patch = "diff --git a/a b/a\n--- a/a\n+++ b/a\n@@ -1 +1 @@\n-x\n+y\n";
  const first = patchesByPath(patch);
  expect([...first.keys()]).toEqual(["a"]);
  expect(patchesByPath(`${patch.slice(0, 4)}${patch.slice(4)}`)).toBe(first);
});
