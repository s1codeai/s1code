import { expect, test } from "nsh/test";
import { displayRect, fit, pagePoint, relativeMark } from "./surface";

test("phone margins do not change a pointer's CSS location or selection", () => {
  const page = { width: 390, height: 844 };
  const frame = fit({ width: 336, height: 800 }, page, 12);
  expect(frame).toEqual({ x: 12, y: 63, width: 312, height: 675 });
  expect(pagePoint({ x: 156, y: 337.5 }, frame, page)).toEqual({ x: 195, y: 422 });
  expect(displayRect({ x: 195, y: 422, width: 195, height: 422 }, frame, page))
    .toEqual({ left: 156, top: 337.5, width: 156, height: 337.5 });
});

test("pointer capture at the edges never selects outside the viewport", () => {
  const size = { width: 719, height: 549 };
  const page = { width: 1440, height: 900 };
  const frame = fit(size, page, 0);
  expect(pagePoint({ x: -5, y: frame.height + 1 }, frame, page)).toEqual({ x: 0, y: 899 });
  expect(pagePoint({ x: frame.width, y: -4 }, frame, page)).toEqual({ x: 1439, y: 0 });
});

test("document pins scroll with the decoded frame and fixed elements stay in place", () => {
  const page = { width: 600, height: 540, document: 4 };
  const rect = { x: 120, y: 65, width: 46, height: 30 };
  const point = { x: 135, y: 74 };
  const mark = {
    id: "1", offset: 0, tint: 0, document: 4, point,
    hit: { tag: "button", name: "Pick", selector: "#pick", context: "Pick", rect, scroll: { x: 2, y: 15 }, fixed: false, ancestor: 0 },
  };
  const scroll = { x: 17, y: 35 };
  expect(relativeMark(mark, page, scroll)).toEqual({ ...rect, x: 105, y: 45, point: { x: 120, y: 54 } });
  expect(relativeMark(mark, page, { x: 0, y: 240 })).toBe(undefined);
  expect(relativeMark(mark, { ...page, document: 5 }, scroll)).toBe(undefined);
  expect(relativeMark({ ...mark, hit: { ...mark.hit, fixed: true } }, page, scroll)).toEqual({ ...rect, point });
});
