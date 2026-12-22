import { expect, test } from "nsh/test";
import { foldEntries, type FoldEntry } from "./motion";
import { displacedChips } from "./NoticeChips";

const chips = (...ids: string[]) => ids.map((id) => ({ id, label: id }));
const held = (...ids: string[]): FoldEntry<{ id: string; label: string }>[] => chips(...ids).map((value) => ({ value, arriving: false, leaving: false }));
const states = (entries: FoldEntry<{ id: string }>[]) => entries.map(({ value, arriving, leaving }) => `${value.id}${arriving ? "+" : ""}${leaving ? "-" : ""}`);

test("a leaving chip keeps its place until it is gone, and comes back without arriving again", () => {
  const left = foldEntries(held("a", "b", "c"), chips("a", "c"), true);
  expect(states(left)).toEqual(["a", "b-", "c"]);
  expect(states(foldEntries(left, chips("a", "b", "c"), true))).toEqual(["a", "b", "c"]);
  expect(states(foldEntries(held("b"), chips("a", "b"), true))).toEqual(["a+", "b"]);
  expect(states(foldEntries(held("a"), chips("b"), true))).toEqual(["a-", "b+"]);
  expect(states(foldEntries(held("a", "b"), chips("c"), false))).toEqual(["c"]);
});

test("only chips that moved, or took the place of one, count as displaced", () => {
  expect(displacedChips(chips("question"), chips("background", "question"))).toEqual(["background", "question"]);
  expect(displacedChips(chips("background"), chips("background", "question"))).toEqual([]);
  expect(displacedChips(chips("background", "question"), chips("question"))).toEqual(["question"]);
  expect(displacedChips([], chips("background"))).toEqual([]);
  expect(displacedChips([{ id: "background", label: "npm run build" }, ...chips("question")], [{ id: "background", label: "2 tasks" }, ...chips("question")])).toEqual(["question"]);
});
