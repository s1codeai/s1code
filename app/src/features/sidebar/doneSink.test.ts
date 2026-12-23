import { expect, test } from "nsh/test";
import { sinkPlan } from "./doneSink";

const view = { top: 100, height: 600 };
const head = 32;
const pad = 8;

function spans(section: number, rows: number, scrolled = 0) {
  const natural = section + head + rows + pad;
  const height = Math.max(view.height, natural);
  const slack = height - natural;
  const top = view.top - scrolled;
  return {
    view,
    content: { top, height },
    section: { top: top + section + slack, height: head + rows },
    body: { top: top + section + slack + head, height: rows },
  };
}

const rest = view.top + view.height - pad - head;

test("an unscrolled list keeps still while Done sinks to the bottom edge", () => {
  const all = spans(450, 3000);
  expect(sinkPlan(all)).toEqual({ drop: rest - all.section.top, lift: 0, offset: 0 });
});

test("a few Done rows sink by their own height", () => {
  expect(sinkPlan(spans(200, 90))).toEqual({ drop: 90, lift: 0, offset: 0 });
});

test("a scrolled short list returns to its start with the section", () => {
  const all = spans(450, 3000, 190);
  expect(sinkPlan(all)).toEqual({ drop: rest - all.section.top, lift: 190, offset: 0 });
});

test("a scrolled long list stops at the end it has without the Done rows", () => {
  const all = spans(1000, 3000, 700);
  const end = 1000 + head + pad - view.height;
  expect(sinkPlan(all)).toEqual({ drop: 700 - end, lift: 700 - end, offset: end });
});

test("a header below the visible list stays where it is", () => {
  expect(sinkPlan(spans(1000, 3000, 100))).toEqual({ drop: 0, lift: 0, offset: 100 });
});
