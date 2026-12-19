import { expect, test } from "nsh/test";
import { relativePath } from "../thread/paths";
import { turnPatch, turnsWithEdits, type PatchEdit } from "./patch";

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
