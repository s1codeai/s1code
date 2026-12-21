import { expect, test } from "nsh/test";
import { ROW_CARD_CLOSE_GRACE_MS, rowCards } from "./rowCard";

function manualClock() {
  let timers: { at: number; run: () => void }[] = [];
  let time = 0;
  return {
    after(ms: number, run: () => void) {
      const timer = { at: time + ms, run };
      timers.push(timer);
      return () => {
        timers = timers.filter((other) => other !== timer);
      };
    },
    advance(ms: number) {
      time += ms;
      const due = timers.filter((timer) => timer.at <= time);
      timers = timers.filter((timer) => timer.at > time);
      for (const timer of due) timer.run();
    },
  };
}

const rows = ["a", "b", "c", "d", "e"];

function shownOf(cards: ReturnType<typeof rowCards>) {
  return rows.filter((key) => cards.open(key));
}

test("the card follows the pointer from row to row at once and never leaves a gap", () => {
  for (const closeFirst of [true, false]) {
    const clock = manualClock();
    const cards = rowCards(clock);
    cards.request("a", true);
    for (const [index, key] of rows.slice(1).entries()) {
      const previous = rows[index]!;
      if (closeFirst) {
        cards.request(previous, false);
        expect(shownOf(cards)).toEqual([previous]);
      }
      cards.request(key, true);
      if (!closeFirst) cards.request(previous, false);
      expect(shownOf(cards)).toEqual([key]);
      clock.advance(ROW_CARD_CLOSE_GRACE_MS);
      expect(shownOf(cards)).toEqual([key]);
    }
  }
});

test("leaving the rows closes the card after a short grace, and coming back keeps it", () => {
  const clock = manualClock();
  const cards = rowCards(clock);
  cards.request("a", true);
  cards.request("a", false);
  clock.advance(ROW_CARD_CLOSE_GRACE_MS - 1);
  cards.request("a", true);
  clock.advance(ROW_CARD_CLOSE_GRACE_MS);
  expect(shownOf(cards)).toEqual(["a"]);
  cards.request("a", false);
  clock.advance(ROW_CARD_CLOSE_GRACE_MS - 1);
  expect(shownOf(cards)).toEqual(["a"]);
  clock.advance(1);
  expect(shownOf(cards)).toEqual([]);
});

test("a press closes the card at once", () => {
  const clock = manualClock();
  const cards = rowCards(clock);
  cards.request("a", true);
  cards.request("a", false);
  cards.dismiss();
  expect(shownOf(cards)).toEqual([]);
  clock.advance(ROW_CARD_CLOSE_GRACE_MS);
  expect(shownOf(cards)).toEqual([]);
});

test("a row that goes away takes only its own card with it", () => {
  const cards = rowCards(manualClock());
  cards.request("a", true);
  cards.forget("b");
  expect(shownOf(cards)).toEqual(["a"]);
  cards.forget("a");
  expect(shownOf(cards)).toEqual([]);
});
