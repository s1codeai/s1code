import { expect, test } from "nsh/test";
import { buildTreeRows, formatBytes } from "./fileTree";

test("buildTreeRows nests directories before files and honors collapse state", () => {
  const files = [
    { path: "README.md", sizeBytes: 120, binary: false },
    { path: "src/parser.rs", sizeBytes: 400, binary: false },
    { path: "src/lib.rs", sizeBytes: 200, binary: false },
    { path: "src/nested/mod.rs", sizeBytes: 80, binary: false },
  ];
  const expanded = buildTreeRows(files, "", new Set());
  expect(expanded.map((row) => `${row.kind}:${row.path}:${row.depth}`)).toEqual([
    "dir:src:0",
    "dir:src/nested:1",
    "file:src/nested/mod.rs:2",
    "file:src/lib.rs:1",
    "file:src/parser.rs:1",
    "file:README.md:0",
  ]);
  const collapsed = buildTreeRows(files, "", new Set(["src"]));
  expect(collapsed.map((row) => `${row.kind}:${row.path}`)).toEqual([
    "dir:src",
    "file:README.md",
  ]);
  const filtered = buildTreeRows(files, "parser", new Set(["src"]));
  expect(filtered.map((row) => `${row.kind}:${row.path}`)).toEqual([
    "dir:src",
    "file:src/parser.rs",
  ]);
});

test("formatBytes formats readable units", () => {
  expect(formatBytes(0)).toBe("0 B");
  expect(formatBytes(512)).toBe("512 B");
  expect(formatBytes(1536)).toBe("1.5 KB");
  expect(formatBytes(15360)).toBe("15 KB");
  expect(formatBytes(2 * 1024 * 1024)).toBe("2.0 MB");
});
