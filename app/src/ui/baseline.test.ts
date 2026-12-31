import { expect, test } from "nsh/test";
import { baselineDrop, baselineLift, type TextBox } from "./baseline";

const laid = (height: number, ascender: number, descender: number, capHeight: number, y = 0) => ({ bounds: { origin: { y }, size: { height } }, ascender, descender, capHeight });
const below = (box: TextBox, line: ReturnType<typeof laid>, pixelRatio = 2) => {
  const { origin, size } = line.bounds;
  const drawn = Math.round(origin.y + (size.height + line.ascender - line.descender) / 2);
  return drawn + (baselineLift(baselineDrop(line, box), pixelRatio)?.[1] ?? 0) - box.line / 2;
};

const ui = { font: 13, line: 18 };
const nav = { font: 14, line: 20 };
const small = { font: 12, line: 18 };

test("every language gets the same baseline at one size, whatever its fallback font reports", () => {
  const core: [TextBox, number, Record<string, ReturnType<typeof laid>>][] = [
    [small, 4, { latin: laid(18, 13, 5, 8.46), chinese: laid(18, 13, 5, 10.04), korean: laid(18.36, 13, 5, 8.4), thai: laid(18.8, 14, 4, 9.09), arabic: laid(18, 13, 5, 8.54) }],
    [ui, 4.5, { latin: laid(18, 14, 4, 9.16), chinese: laid(18, 14, 4, 10.88), korean: laid(18.39, 14, 4, 9.1), thai: laid(18.87, 14, 4, 9.85), hindi: laid(18, 13, 5, 8.74) }],
    [nav, 5, { latin: laid(20, 15, 5, 9.86), chinese: laid(20, 15, 5, 11.71), korean: laid(20.42, 15, 5, 9.8), thai: laid(20.94, 16, 4, 10.61), hindi: laid(20, 14, 6, 9.41) }],
  ];
  for (const [box, offset, languages] of core) {
    for (const line of Object.values(languages)) expect(below(box, line)).toBe(offset);
  }
});

test("the web font box, half points and all, ends on the same baseline", () => {
  expect(below(small, laid(18, 12, 3, 8.4))).toBe(4);
  expect(below(ui, laid(18, 13, 3, 9.1))).toBe(4.5);
  expect(below(nav, laid(20, 14, 3, 9.8))).toBe(5);
});

test("a title cut at the edge of its row keeps the baseline of one that fits", () => {
  expect(below(nav, laid(16.488, 13.535, 2.953, 9.864, 1.465))).toBe(below(nav, laid(20, 15, 5, 9.864)));
});

test("the baseline lands on a device pixel at every density", () => {
  for (const ratio of [1, 2, 3]) {
    for (const box of [ui, nav, small]) expect(Math.abs((below(box, laid(box.line, box.line - 4, 4, 9), ratio) * ratio + box.line * ratio / 2) % 1)).toBeLessThan(1e-9);
  }
});

test("a line without font metrics stays where it is", () => {
  expect(baselineDrop(laid(18, 15.6, 2.4, 0), ui)).toBe(0);
  expect(baselineLift(0.2, 2)).toBe(undefined);
});
