import { expect, test } from "nsh/test";
import { createPace, doingIn, workOn, type Doing, type Work } from "./doing";
import { placeMessages } from "./messages";
import { chatOf } from "./testChat";

const a = chatOf("a", 0);

test("the kind of a step picks the word, never its command or its file", () => {
  expect(workOn(a.reads())).toBe("reading");
  expect(workOn(a.runs())).toBe("running");
  expect(workOn(a.item("editDiff"))).toBe("editing");
  expect(workOn(a.sends("cache"))).toBe("delegating");
  expect(workOn(a.follows("cache"))).toBe("delegating");
  expect(workOn(a.item("generic", { tool: "mcp__s1code__create_threads", action: "call" }))).toBe("delegating");
  expect(workOn(a.item("generic", { tool: "mcp__docs__lookup", action: "call" }))).toBe("using");
  expect(workOn(a.item("generic", { tool: "WebSearch", action: "search", webSearch: true }))).toBe("researching");
  expect(workOn(a.item("generic", { tool: "WebFetch", action: "fetch" }))).toBe("researching");
  expect(workOn(a.item("readSearch", { action: "read", viewedImage: "shot.png" }))).toBe("looking");
  expect(workOn(a.compacts())).toBe("compacting");
});

test("a step that still runs wins over a later one that ended", () => {
  const items = [a.asks("Go"), a.runs("running"), a.reads()];
  const doing = doingIn(items, placeMessages(items, { ...a.turn, endedAt: undefined }));
  expect([doing.work, doing.live]).toEqual(["running", true]);
});

function watching() {
  const pace = createPace();
  let now = 0;
  let due: number | undefined;
  let doing: Doing = { work: "thinking", step: "", live: false };
  const seen: [Work, number][] = [];
  const look = () => {
    const { work, again } = pace("a", doing, now);
    due = again === undefined ? undefined : now + again;
    if (seen.at(-1)?.[0] !== work) seen.push([work, now]);
  };
  const until = (time: number) => {
    if (due === undefined || due > time) now = time;
    else {
      now = due;
      look();
      until(time);
    }
  };
  look();
  return {
    seen,
    until,
    at(time: number, next: Doing) {
      until(time);
      doing = next;
      look();
    },
  };
}

test("steps that flash by do not make the word flash", () => {
  const view = watching();
  for (let index = 0; index < 41; index++) {
    view.at(3000 + index * 100, { work: index % 2 ? "reading" : "running", step: `s${index}`, live: index % 3 === 0 });
  }
  view.until(20_000);
  const times = view.seen.map(([, time]) => time);
  expect(times.every((time, index) => index === 0 || time - (times[index - 1] ?? 0) >= 1500)).toBe(true);
  expect(view.seen.length <= 6).toBe(true);
  expect(view.seen.at(-1)?.[0]).toBe("thinking");
});

test("the word of a step outlasts the step a little, and the same kind changes nothing", () => {
  const view = watching();
  view.at(3000, { work: "reading", step: "a", live: true });
  view.at(3050, { work: "reading", step: "a", live: false });
  view.at(4500, { work: "reading", step: "b", live: true });
  view.at(4550, { work: "reading", step: "b", live: false });
  view.until(6549);
  expect(view.seen).toEqual([["thinking", 0], ["reading", 3000]]);
  view.until(20_000);
  expect(view.seen).toEqual([["thinking", 0], ["reading", 3000], ["thinking", 6550]]);
});

test("a step that began and ended unseen still gets its word, and another turn starts afresh", () => {
  const pace = createPace();
  expect(pace("a", { work: "thinking", step: "", live: false }, 0).work).toBe("thinking");
  expect(pace("a", { work: "editing", step: "a", live: false }, 5000).work).toBe("editing");
  expect(pace("b", { work: "running", step: "z", live: false }, 5100).work).toBe("thinking");
  expect(pace("c", { work: "running", step: "z", live: true }, 5200).work).toBe("running");
});
