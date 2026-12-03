import { expect, test } from "nsh/test";
import type { WorkspaceEntryView } from "../../store/workbench";
import { flattenTree, formatBytes, gitLetter, type DirState } from "./fileTree";

function entry(path: string, kind: "file" | "dir"): WorkspaceEntryView {
  return { name: path.split("/").pop() ?? path, path, kind, ignored: false, changedInside: false, binary: false } as WorkspaceEntryView;
}

function dir(entries: WorkspaceEntryView[]): DirState {
  return { entries, loading: false, error: null, truncated: false };
}

test("only expanded and loaded directories contribute rows", () => {
  const dirs = new Map<string, DirState>([
    ["", dir([entry("src", "dir"), entry("docs", "dir"), entry("README.md", "file")])],
    ["src", dir([entry("src/lib", "dir"), entry("src/main.rs", "file")])],
    ["src/lib", dir([entry("src/lib/a.rs", "file")])],
  ]);
  const rows = flattenTree(dirs, new Set(["src", "docs"]));
  expect(rows.map((row) => `${row.depth}:${row.entry.path}`)).toEqual(["0:src", "1:src/lib", "1:src/main.rs", "0:docs", "0:README.md"]);
  expect(rows[0]!.open).toBe(true);
  expect(rows[1]!.open).toBe(false);
});

test("git letters and sizes", () => {
  expect(gitLetter("modified")).toBe("M");
  expect(gitLetter("untracked")).toBe("U");
  expect(gitLetter(null)).toBe(null);
  expect(formatBytes(1536)).toBe("1.5 KB");
});
