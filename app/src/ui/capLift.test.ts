import { expect, test } from "nsh/test";
import { capDrop, capLift } from "./capLift";

const line = (height: number, ascender: number, descender: number, capHeight: number) => ({ text: "Ag", bounds: { size: { height } }, ascender, descender, capHeight });
const lifted = (height: number, ascender: number, descender: number, capHeight: number, pixelRatio: number) => {
  const drop = capDrop(line(height, ascender, descender, capHeight));
  const lift = 0 - (capLift(drop, pixelRatio)?.[1] ?? 0);
  return { lift, capOffset: Number((drop - lift).toFixed(2)) };
};

test("text lifts by the whole device pixels that bring its capitals to the middle of its line", () => {
  expect(lifted(18, 14, 4, 8.455, 2)).toEqual({ lift: 1, capOffset: -0.23 });
  expect(lifted(18, 14, 4, 9.16, 2)).toEqual({ lift: 0.5, capOffset: -0.08 });
  expect(lifted(20, 15, 5, 9.864, 2)).toEqual({ lift: 0, capOffset: 0.07 });
  expect(lifted(19, 14, 5, 8.748, 2)).toEqual({ lift: 0, capOffset: 0.13 });
  expect(lifted(18, 13, 5, 8.748, 2)).toEqual({ lift: -0.5, capOffset: 0.13 });
  expect(lifted(18, 14, 4, 8.455, 1)).toEqual({ lift: 1, capOffset: -0.23 });
  expect(lifted(18, 14, 4, 9.16, 1)).toEqual({ lift: 0, capOffset: 0.42 });
});

test("a baseline the engine reports between points counts where it is drawn, on the next whole point", () => {
  expect(lifted(20, 14, 3, 9.8, 2)).toEqual({ lift: 1, capOffset: 0.1 });
  expect(lifted(18, 12, 3, 8.4, 2)).toEqual({ lift: 1, capOffset: -0.2 });
  expect(lifted(18, 13, 3, 9.1, 2)).toEqual({ lift: 0.5, capOffset: -0.05 });
});

test("a line without font metrics stays where it is", () => {
  expect(capDrop(line(18, 15.6, 2.4, 0))).toBe(0);
  expect(capLift(0.2, 2)).toBe(undefined);
});
