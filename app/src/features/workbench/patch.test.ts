import { expect, test } from "nsh/test";
import { compactCount, relativeTo, turnPatch, turnsWithEdits, type PatchEdit } from "./patch";

const edits: PatchEdit[] = [
  { path: "/repo/src/a.ts", turnId: "t1", hunks: [{ oldStart: 1, oldLines: 1, newStart: 1, newLines: 1, lines: ["-old", "+new"] }] },
  { path: "/repo/src/b.ts", turnId: "t2", hunks: [{ oldStart: 3, oldLines: 0, newStart: 3, newLines: 1, lines: ["+added"] }] },
  { path: "/repo/src/a.ts", turnId: "t2", hunks: [{ oldStart: 9, oldLines: 1, newStart: 9, newLines: 1, lines: ["", "-x", "+y"] }] },
];

test("a turn patch keeps only that turn's edits, relative to the workspace", () => {
  const patch = turnPatch(edits, "t2", "/repo");
  expect(patch).toContain("diff --git a/src/b.ts b/src/b.ts");
  expect(patch).toContain("@@ -9,1 +9,1 @@\n \n-x\n+y");
  expect(patch).not.toContain("-old");
});

test("all turns merge hunks per file in first-seen order", () => {
  const patch = turnPatch(edits, null, "/repo");
  expect(patch.indexOf("a/src/a.ts")).toBeLessThan(patch.indexOf("a/src/b.ts"));
  expect(patch.match(/diff --git/g)?.length).toBe(2);
  expect(turnPatch([], null)).toBe("");
});

test("helpers", () => {
  expect(relativeTo("/repo/x", "/repo/")).toBe("x");
  expect(relativeTo("/other/x", "/repo")).toBe("/other/x");
  expect(turnsWithEdits(edits)).toEqual(["t1", "t2"]);
  expect(compactCount(308)).toBe("308");
  expect(compactCount(2611)).toBe("2.6k");
  expect(compactCount(26110)).toBe("26k");
});
