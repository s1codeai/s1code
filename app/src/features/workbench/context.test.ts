import { expect, test } from "nsh/test";
import type { ContextReportView } from "../../store/types";
import { autoCompactOf, freeSpace, orderedSlices, sectionOf, toneOf } from "./context";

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

const report = (slices: ContextReportView["slices"], window = 200_000) =>
  ({ available: true, used: 100_000, window, slices, mcpTools: [], memoryFiles: [], updatedAt: 0 }) as ContextReportView;

test("free space leaves out what auto-compact keeps in reserve", () => {
  const messages = { kind: "messages" as const, tokens: 100_000 };
  expect(freeSpace(report([messages]))).toBe(100_000);
  expect(freeSpace(report([messages, { kind: "autocompactBuffer", tokens: 33_000 }]))).toBe(67_000);
});

test("auto-compact reads as on, off or unknown", () => {
  const messages = { kind: "messages" as const, tokens: 100_000 };
  expect(autoCompactOf(report([messages, { kind: "autocompactBuffer", tokens: 20_000 }]))).toEqual({ on: true, share: 0.9 });
  expect(autoCompactOf(report([messages]))).toEqual({ on: false });
  expect(autoCompactOf(report([]))).toBeUndefined();
  expect(autoCompactOf(report([messages], 0))).toBeUndefined();
  expect(autoCompactOf(undefined)).toBeUndefined();
});
