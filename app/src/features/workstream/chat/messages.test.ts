import { expect, test } from "nsh/test";
import type { ItemLayout, TurnView } from "../../../store/types";
import { placeMessages, type Place } from "./messages";
import { chatOf } from "./testChat";

const a = chatOf("a", 0);
const running = { ...a.turn, endedAt: undefined };
const stopped = { ...a.turn, stopReason: "cancelled" } as TurnView;
const failed = { ...a.turn, stopReason: "failed" } as TurnView;

function placed(items: ItemLayout[], turn: TurnView = a.turn): Record<string, Place | undefined> {
  const places = placeMessages(items, turn);
  return Object.fromEntries(items.flatMap((item) => item.kind === "agentMsg" ? [[item.text, places.get(item.itemId)]] : []));
}

test("the reply before the first step and the last message stay, notes between steps do not", () => {
  const items = [a.asks("Why?"), a.says("opening"), a.runs(), a.says("one"), a.runs(), a.says("two"), a.reads(), a.says("answer")];
  expect(placed(items)).toEqual({ opening: "message", one: "process", two: "process", answer: "message" });
  expect(placed(items.slice(0, 3), running)).toEqual({ opening: "message" });
  expect(placed(items.slice(0, 7), running)).toEqual({ opening: "message", one: "process", two: "process" });
  expect(placed(items, running)).toEqual({ opening: "message", one: "process", two: "process", answer: "undecided" });
});

test("a message with substance stays wherever it is", () => {
  const items = [a.asks("Why?"), a.runs(), a.says("found", { substantial: true }), a.runs(), a.says("answer")];
  expect(placed(items)).toEqual({ found: "message", answer: "message" });
  expect(placed(items.slice(0, 4), running)).toEqual({ found: "message" });
});

test("the phase an agent reports wins over a guess", () => {
  const items = [
    a.asks("Why?"), a.says("opening", { phase: "commentary" }), a.runs(), a.says("note", { phase: "commentary", substantial: true }),
    a.runs(), a.says("half", { phase: "answer" }), a.runs(), a.says("answer", { phase: "answer", status: "running" }),
  ];
  expect(placed(items, running)).toEqual({ opening: "message", note: "process", half: "message", answer: "message" });
  expect(placed(items.slice(0, 4))).toEqual({ opening: "message", note: "message" });
});

test("what is said before the first step stays even in several parts", () => {
  const items = [a.asks("Why?"), a.thinks(), a.says("yes"), a.item("plan"), a.compacts(), a.says("and more"), a.runs(), a.says("note"), a.runs(), a.says("answer")];
  expect(placed(items)).toEqual({ yes: "message", "and more": "message", note: "process", answer: "message" });
});

test("an answer in two parts with only a thought between them stays whole", () => {
  const items = [a.asks("Why?"), a.runs(), a.says("first half"), a.thinks(), a.says("second half")];
  expect(placed(items, running)).toEqual({ "first half": "undecided", "second half": "undecided" });
  expect(placed(items)).toEqual({ "first half": "message", "second half": "message" });
});

test("the direct reply to a message sent in between stays like the first one", () => {
  const items = [
    a.asks("Why?"), a.says("opening"), a.runs(), a.says("note"), a.runs(),
    a.asks("Look at the list too"), a.says("will do"), a.runs(), a.says("later"), a.runs(), a.says("answer"),
  ];
  expect(placed(items)).toEqual({ opening: "message", note: "process", "will do": "message", later: "process", answer: "message" });
});

test("a message right before the next words of the user stays, one that led to more steps does not", () => {
  const spoken = [a.asks("Why?"), a.runs(), a.says("done"), a.asks("Thanks"), a.says("ok")];
  expect(placed(spoken)).toEqual({ done: "message", ok: "message" });
  expect(placed(spoken.slice(0, 3), running)).toEqual({ done: "undecided" });
  const busy = [a.asks("Why?"), a.runs(), a.says("note"), a.runs(), a.asks("Stop that"), a.says("ok")];
  expect(placed(busy)).toEqual({ note: "process", ok: "message" });
});

test("a question ends what was said before it and its answer starts anew", () => {
  const items = [a.asks("Clean up"), a.says("opening"), a.runs(), a.says("which one"), a.item("question"), a.says("that one then"), a.runs(), a.says("note"), a.runs()];
  expect(placed(items, running)).toEqual({ opening: "message", "which one": "message", "that one then": "message", note: "process" });
  const waiting = [...items.slice(0, 4), a.item("question", { status: "running" })];
  expect(placed(waiting, running)).toEqual({ opening: "message", "which one": "message" });
  const dismissed = [a.asks("Clean up"), a.item("question", { status: "cancelled" }), a.says("note"), a.runs()];
  expect(placed(dismissed, running)).toEqual({ note: "process" });
});

test("a turn that was stopped or failed leaves no note behind", () => {
  const items = [a.asks("Why?"), a.says("opening"), a.runs(), a.says("found", { substantial: true }), a.runs(), a.says("note")];
  for (const turn of [stopped, failed]) expect(placed(items, turn)).toEqual({ opening: "message", found: "message", note: "process" });
  expect(placed([a.asks("Why?"), a.runs(), a.says("half an answer", { phase: "answer" })], stopped)).toEqual({ "half an answer": "message" });
});

test("a chat that wakes the project gets no opening, and a quiet wake leaves nothing", () => {
  const items = [a.wakes(["cache", "Faster"]), a.says("look"), a.runs(), a.says("answer")];
  expect(placed(items)).toEqual({ look: "process", answer: "message" });
  expect(placed(items.slice(0, 2), running)).toEqual({ look: "undecided" });
  expect(placed(items.slice(0, 3))).toEqual({ look: "process" });
  expect(placed([items[0]!, a.says("look", { phase: "commentary" })])).toEqual({ look: "process" });
  expect(placed(items.slice(0, 2))).toEqual({ look: "message" });
});

test("the last message stays even when steps follow it, if the user asked", () => {
  expect(placed([a.asks("Why?"), a.runs(), a.says("answer"), a.runs()])).toEqual({ answer: "message" });
  expect(placed([a.asks("Why?"), a.runs(), a.says("answer"), a.runs()], running)).toEqual({ answer: "process" });
});

test("a page that leaves steps out gives the same places as the whole turn", () => {
  const turns = [
    [a.asks("Why?"), a.says("opening"), a.runs(), a.says("one"), a.runs(), a.says("two"), a.reads(), a.says("answer")],
    [a.asks("Why?"), a.runs(), a.says("one"), a.runs(), a.says("answer"), a.runs()],
    [a.wakes(["cache", "Faster"]), a.says("look"), a.runs()],
    [a.asks("Why?"), a.says("opening"), a.says("more"), a.runs(), a.asks("And?"), a.runs(), a.says("note"), a.runs(), a.says("answer")],
    [a.asks("Why?"), a.says("opening"), a.runs(), a.says("one"), a.runs(), a.says("two"), a.reads(), a.runs(), a.wants(), a.runs(), a.says("answer")],
  ];
  for (const items of turns) {
    const page = items.flatMap((item, index) => {
      if (item.kind === "execCommand" || item.kind === "readSearch") return [];
      const after = items[index + 1]?.kind;
      return [{ ...item, omitsSteps: after === "execCommand" || after === "readSearch" }];
    });
    expect(placed(page)).toEqual(placed(items));
  }
});

test("what is shown while a turn runs never disappears when it ends", () => {
  const items = [
    a.asks("Why?"), a.says("opening"), a.runs(), a.says("note"), a.runs(), a.says("found", { substantial: true }), a.runs(),
    a.asks("And?"), a.says("sure"), a.sends("cache"), a.says("half", { phase: "answer" }), a.runs(), a.says("answer"),
  ];
  const shown = new Set<string>();
  for (let count = 1; count <= items.length; count++) {
    const places = placeMessages(items.slice(0, count), running);
    for (const id of shown) expect(places.get(id)).toBe("message");
    for (const [id, place] of places) if (place === "message") shown.add(id);
  }
  expect(shown.size).toBe(4);
  for (const turn of [a.turn, stopped, failed]) {
    const places = placeMessages(items, turn);
    for (const id of shown) expect(places.get(id)).toBe("message");
  }
});

test("the last words before a request of the project stay above it", () => {
  const opening = [a.asks("Clean up"), a.says("opening"), a.runs()];
  const posted = [...opening, a.says("which one"), a.posts(), a.wants()];
  expect(placed(posted.slice(0, 5), running)).toEqual({ opening: "message", "which one": "process" });
  expect(placed(posted, running)).toEqual({ opening: "message", "which one": "message" });
  const permission = [...opening, a.says("now the baseline"), a.runs("pending"), a.wants({ blocks: true })];
  expect(placed(permission, running)).toEqual({ opening: "message", "now the baseline": "message" });
  const settled = [...posted.slice(0, 5), a.wants({ status: "completed" }), a.runs(), a.says("answer")];
  expect(placed(settled)).toEqual({ opening: "message", "which one": "message", answer: "message" });
  const noted = a.says("now the baseline", { phase: "commentary" });
  expect(placed([...opening, noted, a.runs("pending"), a.wants()], running)).toEqual({ opening: "message", "now the baseline": "message" });
  expect(placed([...opening, noted, a.item("question", { status: "pending" })], running)).toEqual({ opening: "message", "now the baseline": "message" });
  expect(placed([...opening, a.says("a login"), a.item("secretRequest", { status: "pending" })], running)).toEqual({ opening: "message", "a login": "message" });
});

test("a request leaves every other note where it was", () => {
  const notes = [a.asks("Clean up"), a.says("opening"), a.runs(), a.says("one"), a.runs(), a.says("two"), a.runs(), a.reads()];
  expect(placed([...notes, a.wants()], running)).toEqual({ opening: "message", one: "process", two: "message" });
  expect(placed([...notes, a.wants({ childThreadId: "cache" })], running)).toEqual({ opening: "message", one: "process", two: "process" });
});
