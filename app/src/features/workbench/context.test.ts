import { expect, test } from "nsh/test";
import { orderedSlices, sectionOf, toneOf } from "./context";

test("context slices sort into used, reserve, and deferred sections", () => {
  const sorted = orderedSlices([
    { kind: "freeSpace", tokens: 100 },
    { kind: "mcpToolsDeferred", tokens: 5 },
    { kind: "skills", tokens: 3 },
    { kind: "messages", tokens: 10 },
    { kind: "systemPrompt", tokens: 0 },
    { kind: "autocompactBuffer", tokens: 20 },
  ]);
  expect(sorted.map((slice) => slice.kind)).toEqual(["messages", "skills", "autocompactBuffer", "freeSpace", "mcpToolsDeferred"]);
  expect(sorted.map((slice) => sectionOf(slice.kind))).toEqual(["used", "used", "reserve", "reserve", "deferred"]);
});

test("the four largest families get chart colors and the rest stay gray", () => {
  expect(toneOf("messages")).toBe("chart1");
  expect(toneOf("cachedInput")).toBe("chart1");
  expect(toneOf("reasoning")).toBe("chart4");
  expect(toneOf("skills")).toBe("muted");
  expect(toneOf("freeSpace")).toBe("free");
});
