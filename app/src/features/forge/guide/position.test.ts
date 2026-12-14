import { expect, test } from "nsh/test";
import { diffLines, patchChunks } from "../diffLines";
import { locateGuide, type GuideJump } from "./position";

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
