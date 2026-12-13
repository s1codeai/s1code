import { expect, test } from "nsh/test";
import { locateExcerpt } from "./position";

test("source line numbers map to file-local hunks and global side indices", () => {
  const patch = [
    "diff --git a/a b/a", "--- a/a", "+++ b/a", "@@ -0,0 +1,2 @@", "+a", "+b",
    "diff --git a/b b/b", "--- a/b", "+++ b/b", "@@ -4 +4 @@", "-one", "+two",
    "@@ -41,2 +41,3 @@", " context", "--- source", "+++ source", "+tail",
  ].join("\n");
  expect(locateExcerpt(patch, 1, { side: "new", start: 42, end: 43 })).toEqual({ local: 2, start: 4, end: 5 });
  expect(locateExcerpt(patch, 1, { side: "old", start: 42, end: 42 })).toEqual({ local: 2, start: 2, end: 2 });
  expect(locateExcerpt(patch, 1, { side: "new", start: 41, end: 41 })).toBeUndefined();
});
