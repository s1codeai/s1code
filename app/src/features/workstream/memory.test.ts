import { expect, test } from "nsh/test";
import type { MemoryEntryView } from "../../store/types";
import { latestLine, memoryLines } from "./memory";

const line = (text: string, by: MemoryEntryView["by"], day?: string): MemoryEntryView => ({ text, by, day, told: false, evidence: [] });
const lines = [line("old", "you", "2026-12-01"), line("undated", "chat"), line("new", "votes", "2026-12-30"), line("mid", "votes", "2026-12-20")];
const texts = (entries: MemoryEntryView[]) => entries.map((entry) => entry.text);

test("the newest line comes first and undated ones last", () => {
  expect(texts(memoryLines(lines, "all"))).toEqual(["new", "mid", "old", "undated"]);
  expect(latestLine(lines)).toBe("new");
  expect(latestLine([])).toBeUndefined();
});

test("each filter keeps one origin", () => {
  expect(texts(memoryLines(lines, "yours"))).toEqual(["old"]);
  expect(texts(memoryLines(lines, "learned"))).toEqual(["new", "mid"]);
});

test("the line someone came for leads the list", () => {
  expect(texts(memoryLines(lines, "learned", "mid"))).toEqual(["mid", "new"]);
  expect(texts(memoryLines(lines, "learned", "gone"))).toEqual(["new", "mid"]);
});
