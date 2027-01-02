import { expect, test } from "nsh/test";
import type { WorkstreamFileView } from "../../store/types";
import { besides, crumbs, freeName, inPairs, shelfOf, shelvesOf } from "./files";

const file = (path: string, more: Partial<WorkstreamFileView> = {}) => ({ path, mimeType: "text/plain", pinned: false, folder: false, modifiedAt: 1, ...more }) as WorkstreamFileView;
const names = (files: WorkstreamFileView[]) => files.map((entry) => entry.path);

const files = [
  file("notes.md"), file("data", { folder: true }), file("data/run.csv"), file("budget.csv", { pinned: true }),
  file("old.html", { mimeType: "text/html", modifiedAt: 1 }), file("new.html", { mimeType: "text/html", modifiedAt: 5 }),
  file("kept.html", { mimeType: "text/html", pinned: true }), file("data/run.html", { mimeType: "text/html" }),
];

test("pages lead a folder, pinned and new ones first", () => {
  expect(names(shelfOf(files, "", "").pages)).toEqual(["kept.html", "new.html", "old.html"]);
  expect(names(shelfOf(files, "", "").rows)).toEqual(["budget.csv", "data", "notes.md"]);
  expect(names(shelfOf(files, "data", "").pages)).toEqual(["data/run.html"]);
});

test("two cards share a row, and the last row may hold one", () => {
  expect(inPairs(["a", "b", "c"])).toEqual([["a", "b"], ["c"]]);
  expect(inPairs([])).toEqual([]);
});

test("a search looks through every folder", () => {
  expect(names(shelfOf(files, "", "RUN").rows)).toEqual(["data/run.csv", "data/run.html"]);
});

test("a folder path splits into places to go back to", () => {
  expect(crumbs("data/2026")).toEqual([{ name: "data", path: "data" }, { name: "2026", path: "data/2026" }]);
});

test("a new folder never takes a used name", () => {
  expect(freeName(new Set(["data", "New folder", "New folder 2"]), "New folder")).toBe("New folder 3");
});

test("files a chat made and files the user added sit apart, pinned ones above both", () => {
  const mixed = [file("made.md"), file("added.pdf", { byUser: true }), file("kept.csv", { pinned: true, byUser: true }), file("data/inner.csv")];
  const parts = (filter: "all" | "made" | "reference" | "known") => shelvesOf(mixed, filter).map(({ part, shelf }) => [part, ...names(shelf.rows)]);
  expect(parts("all")).toEqual([["pinned", "kept.csv"], ["made", "made.md"], ["reference", "added.pdf"]]);
  expect(parts("reference")).toEqual([["reference", "kept.csv", "added.pdf"]]);
  expect(parts("known")).toEqual([]);
});

test("turning goes through a folder in the order the library shows it", () => {
  const files = [
    file("b.txt"), file("Plan.html", { mimeType: "text/html" }), file("notes.md", { byUser: true }), file("a.txt"), file("Data", { folder: true }),
    file("Data/2.csv"), file("Data/1.csv"), file("kept.pdf", { pinned: true }),
  ];
  expect(names(besides(files, "a.txt"))).toEqual(["kept.pdf", "Plan.html", "a.txt", "b.txt", "notes.md"]);
  expect(names(besides(files, "Data/2.csv"))).toEqual(["Data/1.csv", "Data/2.csv"]);
});
