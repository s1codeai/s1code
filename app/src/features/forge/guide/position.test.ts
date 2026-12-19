import { expect, test } from "nsh/test";
import { diffLines, patchChunks } from "../diffLines";
import { locateGuide, type GuideJump } from "./position";

test("repeated review jumps share one context index for both sides of a file", () => {
  const chunks = ["@@ -5,2 +7,2 @@\n-old\n+new\n shared\n@@ -21 +31 @@\n-a\n+b\n"];
  const text = chunks[0];
  let reads = 0;
  Object.defineProperty(chunks, "0", { get() { reads++; return text; } });
  const lines = diffLines(chunks);
  reads = 0;
  expect(lines.excerpt(0, { side: "new", start: 7, end: 7 })).toEqual({ side: "new", start: 0, end: 0 });
  expect(lines.excerpt(0, { side: "old", start: 5, end: 6 })).toBeUndefined();
  expect(lines.excerpt(0, { side: "new", start: 8, end: 8 })).toBeUndefined();
  expect(lines.excerpt(0, { side: "old", start: 21, end: 21 })).toEqual({ side: "old", start: 2, end: 2 });
  expect(reads).toBe(1);
});

test("guide excerpts use review line indices and reject context and gaps", () => {
  const patch = [
    "diff --git a/a b/a", "--- a/a", "+++ b/a", "@@ -0,0 +1,2 @@", "+a", "+b",
    "diff --git a/b b/b", "--- a/b", "+++ b/b", "@@ -4 +4 @@", "-one", "+two",
    "@@ -41,2 +41,3 @@", " context", "--- source", "+++ source", "+tail",
  ].join("\n");
  const lines = diffLines(patchChunks(patch));
  const files = [{ path: "a", index: 0 }, { path: "b", index: 1 }];
  const locate = (range: GuideJump["range"]) => locateGuide(files, lines, { path: "b", range })?.range;
  expect(locate({ side: "new", start: 42, end: 43 })).toEqual({ side: "new", start: 4, end: 5 });
  expect(locate({ side: "old", start: 42, end: 42 })).toEqual({ side: "old", start: 2, end: 2 });
  expect(locate({ side: "new", start: 41, end: 41 })).toBeUndefined();
  expect(locate({ side: "new", start: 42, end: 44 })).toBeUndefined();
  expect(locate({ side: "new", start: 4, end: 42 })).toBeUndefined();
  expect(locateGuide(files, lines, { path: "b" })).toEqual({ path: "b" });
  expect(locateGuide(files, lines, { path: "gone" })).toBeUndefined();
});
